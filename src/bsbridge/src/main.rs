//! bsbridge: the quiet local bridge for the Razer BlackShark V2 Pro (2020), USB 1532:0528.
//!
//! One job: let a local web page (or any local tool) control the headset over a locked-down
//! 127.0.0.1 HTTP API. No window, no tray icon, no logging, no files, no background polling, and
//! Synapse does not need to be running. Headset hardware goes over HID; THX effects go through
//! Razer's installed THX DLL, loaded only when an effect is first requested.
//!
//! Start it with `bsbridge` (optionally `--port N`). A second copy exits straight away because
//! the port is taken. Stop it from the test page ("Quit bridge") or by ending the process.
#![windows_subsystem = "windows"]
#![allow(dead_code)]

mod controls;
mod headset;
mod json;
mod server;
mod thx;

use std::ffi::c_void;
use std::process::ExitCode;

const DEFAULT_PORT: u16 = 47821;

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn SetPriorityClass(process: *mut c_void, class: u32) -> i32;
    fn SetProcessInformation(process: *mut c_void, class: i32, info: *const c_void, size: u32) -> i32;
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
    let args: Vec<String> = std::env::args().skip(1).collect();
    let port = match args.as_slice() {
        [] => DEFAULT_PORT,
        [flag, n] if flag == "--port" => match n.parse::<u16>() {
            Ok(p) if p >= 1024 => p,
            _ => return ExitCode::from(2),
        },
        _ => return ExitCode::from(2),
    };
    be_unobtrusive();
    match server::serve(port) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE, // most likely: already running (port in use)
    }
}
