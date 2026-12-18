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
use std::path::{Path, PathBuf};
use std::{env, fs, mem, thread::sleep, time::Duration};

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn SetDllDirectoryW(path: *const u16) -> i32;
    fn GetLastError() -> u32;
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

/// Newest ThxV3Native_*.dll in Synapse's install folder.
pub fn find_dll() -> Result<PathBuf, String> {
    let base = env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA is not set")?;
    let dir = PathBuf::from(base).join(r"Razer\RazerAppEngine\User Data\Apps\Common\thxv3common");
    let rd = fs::read_dir(&dir).map_err(|e| format!("THX folder not found ({}): {e}", dir.display()))?;
    let mut best: Option<PathBuf> = None;
    for entry in rd.flatten() {
        let p = entry.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
        if name.starts_with("thxv3native") && name.ends_with(".dll") && best.as_ref().map_or(true, |b| p > *b) {
            best = Some(p);
        }
    }
    best.ok_or_else(|| format!("no ThxV3Native DLL in {}", dir.display()))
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
        // The DLL enumerates audio devices through COM, so the calling thread must have COM
        // initialised (multithreaded, like PowerShell's). S_FALSE / RPC_E_CHANGED_MODE are fine.
        // SAFETY: plain COM init on the current thread with no reserved pointer.
        unsafe { CoInitializeEx(std::ptr::null_mut(), 0) };
        let dll = find_dll()?;
        let dir = dll.parent().ok_or("bad DLL path")?;
        // SAFETY: plain Win32 loader calls with NUL-terminated wide strings that outlive the calls.
        let lib = unsafe {
            SetDllDirectoryW(wide(dir).as_ptr());
            LoadLibraryW(wide(&dll).as_ptr())
        };
        if lib.is_null() {
            return Err(format!("could not load {} (Win32 error {})", dll.display(), unsafe { GetLastError() }));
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
        // bsbridge build misbehaved, and only for `false`.)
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
