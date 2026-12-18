//! One switch that turns every device off.
//!
//! With `--no-device`, Canal refuses to open the headset (HID) or the THX engine, so it cannot
//! read or change anything on the hardware, whatever it is asked. The automated service tests
//! always run this way, which makes it impossible for a test to alter a real headset's settings.
//! It also lets the web app be developed and tested with no headset attached.
//!
//! The switch only ever removes capability, so there is nothing for an attacker to gain from it.

use std::sync::atomic::{AtomicBool, Ordering};

static OFF: AtomicBool = AtomicBool::new(false);

pub fn switch_off() {
    OFF.store(true, Ordering::SeqCst);
}

/// Called at the two places a device can be opened.
pub fn check() -> Result<(), String> {
    if OFF.load(Ordering::SeqCst) {
        Err("device access is switched off (running with --no-device)".into())
    } else {
        Ok(())
    }
}
