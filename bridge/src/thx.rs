//! Driver for Razer's THX engine DLL (ThxV3Native_*.dll), loaded from where Synapse installed it.
//!
//! The DLL is not bundled or copied: it is loaded in place, in this process, and only for the
//! headset's own audio endpoint. Function names and signatures come from the table Synapse itself
//! declares (saved in research/thx-ffi-table.txt). Effects live in the THX audio processing objects
//! that Windows already has installed, so they keep working without Synapse running.
//!
//! All calls must come from one thread at a time (the server is single threaded).

use crate::json::Json;
use std::ffi::{c_char, c_void, CStr, CString};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::{env, fs, mem, thread::sleep, time::Duration};

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn GetLastError() -> u32;
}

/// Search only the library's own folder (for its dependencies) and System32; never the current
/// directory, PATH or the application folder.
const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x100;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;

#[repr(C)]
struct Guid {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

/// WINTRUST_ACTION_GENERIC_VERIFY_V2: ordinary Authenticode verification.
const GENERIC_VERIFY_V2: Guid = Guid { d1: 0x00AA_C56B, d2: 0xCD44, d3: 0x11D0, d4: [0x8C, 0xC2, 0x00, 0xC0, 0x4F, 0xC2, 0x95, 0xEE] };

#[repr(C)]
struct WintrustFileInfo {
    size: u32,
    path: *const u16,
    file: *mut c_void,
    known_subject: *const Guid,
}

#[repr(C)]
struct WintrustData {
    size: u32,
    policy_data: *mut c_void,
    sip_data: *mut c_void,
    ui_choice: u32,
    revocation_checks: u32,
    union_choice: u32,
    file: *const WintrustFileInfo,
    state_action: u32,
    state: *mut c_void,
    url: *const u16,
    prov_flags: u32,
    ui_context: u32,
    signature_settings: *mut c_void,
}

/// The start of CRYPT_PROVIDER_CERT: all that is read from it.
#[repr(C)]
struct ProviderCert {
    size: u32,
    cert: *const c_void,
}

#[link(name = "wintrust")]
extern "system" {
    fn WinVerifyTrust(window: *mut c_void, action: *const Guid, data: *mut WintrustData) -> i32;
    fn WTHelperProvDataFromStateData(state: *mut c_void) -> *mut c_void;
    fn WTHelperGetProvSignerFromChain(provider: *mut c_void, signer: u32, counter_signer: i32, counter_index: u32) -> *mut c_void;
    fn WTHelperGetProvCertFromChain(signer: *mut c_void, index: u32) -> *const ProviderCert;
}

#[link(name = "crypt32")]
extern "system" {
    fn CertGetNameStringW(cert: *const c_void, kind: u32, flags: u32, parameter: *mut c_void, name: *mut u16, length: u32) -> u32;
}

/// The only publisher whose library is loaded.
const PUBLISHER: &str = "Razer USA Ltd.";

/// A file's name without its folder. Messages that reach the web app name the library this way:
/// the folder holds the Windows user's name, and a bug report has no use for it.
fn named(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned())
}

/// Refuses a library that does not carry a valid Authenticode signature from Razer. This stops a
/// swapped-in or corrupted file from being loaded into the bridge. Revocation is not checked
/// online: the bridge never makes network requests.
fn verify_signed(path: &Path) -> Result<(), String> {
    let publisher = publisher_of(path)?;
    if publisher == PUBLISHER {
        Ok(())
    } else {
        Err(format!("refusing to load {}: it is signed by \"{publisher}\", not by {PUBLISHER}", named(path)))
    }
}

/// Who signed a file, if Windows trusts the signature.
fn publisher_of(path: &Path) -> Result<String, String> {
    const WTD_UI_NONE: u32 = 2;
    const WTD_REVOKE_NONE: u32 = 0;
    const WTD_CHOICE_FILE: u32 = 1;
    const WTD_STATEACTION_VERIFY: u32 = 1;
    const WTD_STATEACTION_CLOSE: u32 = 2;
    const WTD_REVOCATION_CHECK_NONE: u32 = 0x10;
    const WTD_CACHE_ONLY_URL_RETRIEVAL: u32 = 0x1000;
    let path_w = wide(path);
    let file = WintrustFileInfo { size: mem::size_of::<WintrustFileInfo>() as u32, path: path_w.as_ptr(), file: std::ptr::null_mut(), known_subject: std::ptr::null() };
    let mut data = WintrustData {
        size: mem::size_of::<WintrustData>() as u32,
        policy_data: std::ptr::null_mut(),
        sip_data: std::ptr::null_mut(),
        ui_choice: WTD_UI_NONE,
        revocation_checks: WTD_REVOKE_NONE,
        union_choice: WTD_CHOICE_FILE,
        file: &file,
        state_action: WTD_STATEACTION_VERIFY,
        state: std::ptr::null_mut(),
        url: std::ptr::null(),
        prov_flags: WTD_REVOCATION_CHECK_NONE | WTD_CACHE_ONLY_URL_RETRIEVAL,
        ui_context: 0,
        signature_settings: std::ptr::null_mut(),
    };
    let invalid_handle = -1isize as *mut c_void; // INVALID_HANDLE_VALUE: no window, never prompt
    // SAFETY: both structs are fully initialised and outlive the calls; the second call releases
    // the state allocated by the first, as the API requires.
    let (status, name) = unsafe {
        let status = WinVerifyTrust(invalid_handle, &GENERIC_VERIFY_V2, &mut data);
        // The signer's name lives in the state, so read it before letting the state go.
        let name = if status == 0 { signer_name(data.state) } else { None };
        data.state_action = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(invalid_handle, &GENERIC_VERIFY_V2, &mut data);
        (status, name)
    };
    if status != 0 {
        return Err(format!("refusing to load {}: its digital signature is not valid (trust status {:#x})", named(path), status as u32));
    }
    name.ok_or_else(|| format!("refusing to load {}: its signer cannot be read", named(path)))
}

/// The display name on the certificate that signed, from a successful verification's state.
///
/// SAFETY: `state` must be the live state of a WinVerifyTrust call that has not been closed.
unsafe fn signer_name(state: *mut c_void) -> Option<String> {
    const CERT_NAME_SIMPLE_DISPLAY_TYPE: u32 = 4;
    let provider = WTHelperProvDataFromStateData(state);
    if provider.is_null() {
        return None;
    }
    let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0);
    if signer.is_null() {
        return None;
    }
    // Index 0 of the chain is the signing certificate itself.
    let leaf = WTHelperGetProvCertFromChain(signer, 0);
    if leaf.is_null() || (*leaf).cert.is_null() {
        return None;
    }
    let mut name = [0u16; 256];
    let length = CertGetNameStringW((*leaf).cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, std::ptr::null_mut(), name.as_mut_ptr(), name.len() as u32);
    // The length counts the closing NUL, so 1 means there is no name.
    (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
}

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
}

pub struct Thx {
    lib: *mut c_void,
    id: CString,
    pub dll_version: String,
}

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// The numbers in a file name, so that 1.1.42 counts as newer than 1.1.9.
fn version_of(name: &str) -> Vec<u64> {
    name.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect()
}

/// Shown in the web app when the library is not there, so it says what to do about it.
const NO_LIBRARY: &str = "Razer's THX library was not found. Install Razer Synapse and let it set up the headset once.";

/// Newest ThxV3Native_*.dll in Synapse's install folder.
pub fn find_dll() -> Result<PathBuf, String> {
    let base = env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let dir = PathBuf::from(base).join(r"Razer\RazerAppEngine\User Data\Apps\Common\thxv3common");
    let rd = fs::read_dir(&dir).map_err(|_| NO_LIBRARY)?;
    let mut best: Option<(Vec<u64>, PathBuf)> = None;
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        if name.starts_with("thxv3native") && name.ends_with(".dll") && best.as_ref().map_or(true, |(newest, _)| version_of(&name) > *newest) {
            best = Some((version_of(&name), p));
        }
    }
    best.map(|(_, p)| p).ok_or_else(|| NO_LIBRARY.to_string())
}

impl Drop for Thx {
    fn drop(&mut self) {
        // Release the audio endpoint. The DLL itself stays mapped (it owns threads of its own).
        let _ = self.call_bool("DeviceTerminate");
    }
}

impl Thx {
    /// Loads the DLL and attaches to the BlackShark V2 Pro's audio endpoint.
    pub fn open() -> Result<Thx, String> {
        crate::gate::check()?;
        // The DLL enumerates audio devices through COM, so the calling thread must have COM
        // initialised (multithreaded, like PowerShell's). S_FALSE / RPC_E_CHANGED_MODE are fine.
        // SAFETY: plain COM init on the current thread with no reserved pointer.
        unsafe { CoInitializeEx(std::ptr::null_mut(), 0) };
        let dll = find_dll()?;
        // Held open without write or delete sharing until it is loaded, so that the file checked
        // is the file that runs.
        const FILE_SHARE_READ: u32 = 1;
        let _held = fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(&dll).map_err(|e| format!("cannot open {}: {e}", named(&dll)))?;
        verify_signed(&dll)?;
        // SAFETY: plain Win32 loader call with a NUL-terminated absolute path that outlives it.
        let lib = unsafe { LoadLibraryExW(wide(&dll).as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if lib.is_null() {
            return Err(format!("could not load {} (Win32 error {})", named(&dll), unsafe { GetLastError() }));
        }
        let mut thx = Thx { lib, id: CString::default(), dll_version: String::new() };
        thx.dll_version = thx.call_str0("GetDLLVersion").unwrap_or_default();
        let container = thx.find_headset_container()?;
        thx.id = CString::new(container).map_err(|_| "bad container id")?;
        if !thx.call_bool("DeviceInitialize")? {
            return Err("DeviceInitialize failed (is the headset's audio device present?)".into());
        }
        sleep(Duration::from_millis(700)); // the DLL needs a moment to attach to the audio endpoint
        Ok(thx)
    }

    pub fn container(&self) -> &str {
        self.id.to_str().unwrap_or("")
    }

    fn sym<T>(&self, name: &str) -> Result<T, String> {
        let c = CString::new(name).map_err(|_| "bad name")?;
        // SAFETY: lib is a live module handle; the name is NUL-terminated.
        let p = unsafe { GetProcAddress(self.lib, c.as_ptr()) };
        if p.is_null() {
            return Err(format!("THX DLL has no export {name}"));
        }
        // SAFETY: T is always an `extern "C"` function pointer type, the same size as `p`.
        Ok(unsafe { mem::transmute_copy::<*mut c_void, T>(&p) })
    }

    /// Reads a string the DLL allocated, then frees it with the DLL's own FreeMalloc.
    fn take_string(&self, p: *mut c_char) -> Result<String, String> {
        if p.is_null() {
            return Err("the THX DLL returned no data".into());
        }
        // SAFETY: the DLL returns a NUL-terminated string.
        let s = unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned();
        if let Ok(free) = self.sym::<extern "C" fn(*mut c_void)>("FreeMalloc") {
            free(p as *mut c_void);
        }
        Ok(s)
    }

    fn find_headset_container(&self) -> Result<String, String> {
        let f: extern "C" fn(i32) -> *mut c_char = self.sym("GetAudioDeviceListBySystem")?;
        let mut seen = String::new();
        for kind in 0..=2 {
            let text = match self.take_string(f(kind)) {
                Ok(t) => t,
                Err(e) => {
                    seen.push_str(&format!(" [kind {kind}: {e}]"));
                    continue;
                }
            };
            let json = match Json::parse(&text) {
                Ok(j) => j,
                Err(e) => {
                    seen.push_str(&format!(" [kind {kind}: unreadable JSON: {e}]"));
                    continue;
                }
            };
            let Some(devices) = json.get("devices").and_then(Json::as_array) else {
                seen.push_str(&format!(" [kind {kind}: no device list in {:?}]", text.chars().take(120).collect::<String>()));
                continue;
            };
            for d in devices {
                let name = d.get("name").and_then(Json::as_str).unwrap_or("");
                if name.contains("BlackShark V2 Pro") {
                    if let Some(id) = d.get("deviceContainerId").and_then(Json::as_str) {
                        return Ok(id.to_string());
                    }
                }
            }
        }
        Err(format!("BlackShark V2 Pro audio device not found in Windows (is the headset on and connected?){seen}"))
    }

    // ---- typed calls: every Razer function takes the container id as its first argument ----

    fn call_str0(&self, name: &str) -> Result<String, String> {
        let f: extern "C" fn() -> *mut c_char = self.sym(name)?;
        self.take_string(f())
    }

    pub fn call_bool(&self, name: &str) -> Result<bool, String> {
        let f: extern "C" fn(*const c_char) -> u8 = self.sym(name)?;
        Ok(f(self.id.as_ptr()) != 0)
    }

    pub fn call_int(&self, name: &str) -> Result<i32, String> {
        let f: extern "C" fn(*const c_char) -> i32 = self.sym(name)?;
        Ok(f(self.id.as_ptr()))
    }

    pub fn call_float(&self, name: &str) -> Result<f32, String> {
        let f: extern "C" fn(*const c_char) -> f32 = self.sym(name)?;
        Ok(f(self.id.as_ptr()))
    }

    pub fn call_string(&self, name: &str) -> Result<String, String> {
        let f: extern "C" fn(*const c_char) -> *mut c_char = self.sym(name)?;
        self.take_string(f(self.id.as_ptr()))
    }

    pub fn set_bool(&self, name: &str, v: bool) -> Result<bool, String> {
        // Passed as a full 32-bit 0 or 1, not a lone byte: on x64 the unused upper bits of a
        // 1-byte argument are undefined, and a callee that reads the whole register would then
        // see a stray bit and turn "off" into "on". (Found the hard way: only the optimised
        // canal build misbehaved, and only for `false`.)
        let f: extern "C" fn(*const c_char, i32) -> u8 = self.sym(name)?;
        Ok(f(self.id.as_ptr(), i32::from(v)) != 0)
    }

    pub fn set_int(&self, name: &str, v: i32) -> Result<bool, String> {
        let f: extern "C" fn(*const c_char, i32) -> u8 = self.sym(name)?;
        Ok(f(self.id.as_ptr(), v) != 0)
    }

    pub fn set_float(&self, name: &str, v: f32) -> Result<bool, String> {
        let f: extern "C" fn(*const c_char, f32) -> u8 = self.sym(name)?;
        Ok(f(self.id.as_ptr(), v) != 0)
    }

    pub fn set_string(&self, name: &str, v: &str) -> Result<bool, String> {
        let f: extern "C" fn(*const c_char, *const c_char) -> u8 = self.sym(name)?;
        let c = CString::new(v).map_err(|_| "text contains a NUL byte")?;
        Ok(f(self.id.as_ptr(), c.as_ptr()) != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unsigned_file_is_refused() {
        // The test executable itself is not signed, so it must not pass the trust check.
        let me = env::current_exe().expect("test exe path");
        let err = verify_signed(&me).expect_err("unsigned file must be refused");
        assert!(err.contains("signature is not valid"), "{err}");
    }

    #[test]
    fn a_library_signed_by_someone_else_is_refused() {
        // Edge is on every Windows machine that runs these, and Microsoft signs the file itself.
        let edge = Path::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe");
        if edge.exists() {
            assert_eq!(publisher_of(edge).as_deref(), Ok("Microsoft Corporation"));
            let err = verify_signed(edge).expect_err("only Razer's library may be loaded");
            assert!(err.contains("not by Razer"), "{err}");
        }
    }

    /// Only reads the file. Skipped where Synapse is not installed.
    #[test]
    fn the_installed_library_passes() {
        if let Ok(dll) = find_dll() {
            assert_eq!(verify_signed(&dll), Ok(()));
        }
    }

    #[test]
    fn versions_compare_by_number() {
        assert!(version_of("thxv3native_v1.1.42.1.dll") > version_of("thxv3native_v1.1.9.1.dll"));
        assert!(version_of("thxv3native_v2.0.0.dll") > version_of("thxv3native_v1.9.9.dll"));
    }

    #[test]
    fn a_missing_file_is_refused() {
        assert!(verify_signed(Path::new(r"C:\definitely\not\here.dll")).is_err());
    }

    #[test]
    fn messages_name_the_library_but_not_the_folder_it_is_in() {
        let path = Path::new(r"C:\Users\someone\AppData\Local\Razer\thxv3native_v1.1.42.1.dll");
        assert_eq!(named(path), "thxv3native_v1.1.42.1.dll");
        assert_eq!(named(Path::new(r"C:\")), "");
        // Whichever way the check fails, what it says holds no folder and no user name.
        let said = verify_signed(path).unwrap_err();
        assert!(!said.contains("someone") && !said.contains("Users") && !said.contains(r"C:\"), "{said}");
    }
}
