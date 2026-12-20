//! canal: the quiet local bridge for the Razer BlackShark V2 Pro (2020), USB 1532:0528.
//!
//! One job: let a local web page (or any local tool) control the headset over a locked-down
//! 127.0.0.1 HTTP API. No window, no tray icon, no logging, no files, no background polling, and
//! Synapse does not need to be running. Headset hardware goes over HID; THX effects go through
//! Razer's installed THX DLL, loaded only when an effect is first requested.
//!
//! Start it with `canal` (optionally `--port N`, and `--tune name=value` to adjust a pacing
//! limit within its safe range, see tuning.rs; `--allow-origin <origin>` to let one hosted web
//! page pair with it, see pairing.rs). A second copy exits straight away because
//! the port is taken. Stop it from the web app, the test page ("Quit bridge") or by ending the
//! process. The installer registers `canal:` links to start it again.
#![windows_subsystem = "windows"]
#![allow(dead_code)]

mod about;
mod controls;
mod gate;
mod headset;
mod json;
mod pairing;
mod server;
mod thx;
mod tuning;

use std::ffi::c_void;
use std::process::ExitCode;

const DEFAULT_PORT: u16 = 47821;

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn SetPriorityClass(process: *mut c_void, class: u32) -> i32;
    fn SetProcessInformation(process: *mut c_void, class: i32, info: *const c_void, size: u32) -> i32;
    fn SetProcessMitigationPolicy(policy: i32, buffer: *const c_void, length: usize) -> i32;
    fn SetDefaultDllDirectories(flags: u32) -> i32;
}

/// Turns on the Windows exploit mitigations that cost nothing for a program like this one. Each
/// call is independent and best-effort: an older Windows that lacks one simply skips it.
///
/// * No child processes: the bridge never starts anything, so it is not allowed to, which takes
///   "run a program" off the table even if the bridge were hijacked.
/// * Image loading: no DLLs from network shares or low-integrity locations, System32 first.
/// * Extension points: no legacy injection hooks (AppInit DLLs and similar).
/// * DLL search: System32 only by default, never the current directory or PATH.
fn lock_down_process() {
    const PROCESS_EXTENSION_POINT_DISABLE_POLICY: i32 = 6;
    const PROCESS_IMAGE_LOAD_POLICY: i32 = 10;
    const PROCESS_CHILD_PROCESS_POLICY: i32 = 13;
    const NO_REMOTE_IMAGES: u32 = 1;
    const NO_LOW_LABEL_IMAGES: u32 = 1 << 1;
    const PREFER_SYSTEM32_IMAGES: u32 = 1 << 2;
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x800;
    let apply = |policy: i32, flags: u32| {
        // SAFETY: each policy structure is a single 32-bit flag word, exactly as the API defines.
        unsafe { SetProcessMitigationPolicy(policy, &flags as *const u32 as *const c_void, 4) };
    };
    apply(PROCESS_CHILD_PROCESS_POLICY, 1);
    apply(PROCESS_IMAGE_LOAD_POLICY, NO_REMOTE_IMAGES | NO_LOW_LABEL_IMAGES | PREFER_SYSTEM32_IMAGES);
    apply(PROCESS_EXTENSION_POINT_DISABLE_POLICY, 1);
    // SAFETY: documented call with a valid flag.
    unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}

/// Runs at below-normal priority with Windows' efficiency (EcoQoS) hint, so the bridge can never
/// compete with a game or with work.
fn be_unobtrusive() {
    #[repr(C)]
    struct PowerThrottling {
        version: u32,
        control_mask: u32,
        state_mask: u32,
    }
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    const PROCESS_POWER_THROTTLING: i32 = 4;
    let t = PowerThrottling { version: 1, control_mask: 1, state_mask: 1 };
    // SAFETY: documented Win32 calls on the current process with a correctly sized struct.
    unsafe {
        let me = GetCurrentProcess();
        SetPriorityClass(me, BELOW_NORMAL_PRIORITY_CLASS);
        SetProcessInformation(me, PROCESS_POWER_THROTTLING, &t as *const _ as *const c_void, std::mem::size_of::<PowerThrottling>() as u32);
    }
}

fn main() -> ExitCode {
    // --port N        listen on another port (1024 or higher)
    // --no-device     never open the headset or the THX engine (tests, UI development)
    // --tune name=value  adjust one pacing limit within its safe range (see tuning.rs); repeatable
    // --allow-origin O   let this one web page pair with the bridge (see pairing.rs); once only
    // --link             nothing after this is read. A `canal:` link starts Canal as
    //                    `canal.exe --allow-origin O --link "<the link>"`, and a link is written by
    //                    whoever made the web page, so none of it may become an option.
    let mut port = DEFAULT_PORT;
    let mut allowed_origin: Option<String> = None;
    let mut tuning = tuning::Tuning::standard();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--port" => match args.next().and_then(|n| n.parse::<u16>().ok()) {
                Some(p) if p >= 1024 => port = p,
                _ => return ExitCode::from(2),
            },
            "--no-device" => gate::switch_off(),
            "--link" => break,
            "--tune" => match args.next().map(|spec| tuning.apply(&spec)) {
                Some(Ok(())) => {}
                _ => return ExitCode::from(2),
            },
            "--allow-origin" => match args.next().map(|o| pairing::parse_origin(&o)) {
                Some(Ok(o)) if allowed_origin.is_none() => allowed_origin = Some(o),
                _ => return ExitCode::from(2),
            },
            _ => return ExitCode::from(2),
        }
    }
    tuning::init(tuning);
    lock_down_process();
    be_unobtrusive();
    match server::serve(port, allowed_origin) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE, // most likely: already running (port in use)
    }
}
