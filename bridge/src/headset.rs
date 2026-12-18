//! Headset-side controls over the 2.4 GHz receiver's HID control channel (BlackShark V2 Pro,
//! USB 1532:0528): battery, auto power-off and sidetone. Protocol decoded from Synapse's own log
//! on this machine and verified on the hardware.
//!
//! Frame layout:  FF 0A 00 | kind 04 module F1 | len reg data...   (len counts itself, reg and data)
//!   kind: FD = read, FF = write.   Reply: FF <n> 05 | FE 12 04 1F | len reg data...
//! A reply is fresh when <n> != 01; the receiver repeats its last answer as "FF 01 00 ..." until the
//! headset sends a new one. Writes are not acknowledged, so they are verified by reading back where
//! the headset supports it.

use hidapi::{HidApi, HidDevice};
use std::{thread::sleep, time::Duration};

const VID: u16 = 0x1532;
const PID: u16 = 0x0528;
const USAGE_PAGE: u16 = 0xFF00;
const REPORT_LEN: usize = 64;
/// What a read reports when the dongle is present but the headset does not answer.
pub const NO_REPLY: &str = "no fresh reply (headset off or out of range?)";

const KIND_READ: u8 = 0xFD;
const KIND_WRITE: u8 = 0xFF;
const MODULE_POWER: u8 = 0x12; // battery, silence detection (auto power-off)
const MODULE_MIC: u8 = 0x0E; // sidetone
const REG_BATTERY: u8 = 0x05;
const REG_SILENCE: u8 = 0x41;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charge {
    Discharging,
    Charging,
    Full,
    Unknown(u8),
}

impl Charge {
    pub fn name(self) -> &'static str {
        match self {
            Charge::Discharging => "discharging",
            Charge::Charging => "charging",
            Charge::Full => "full",
            Charge::Unknown(_) => "unknown",
        }
    }
}

#[derive(Debug)]
pub struct Status {
    /// The receiver is plugged in but the headset may be off or asleep.
    pub connected: bool,
    pub charge: Charge,
    /// Percent. Not reliable while charging, so it is withheld then.
    pub percent: Option<u8>,
    pub millivolts: u16,
}

pub struct Headset {
    dev: HidDevice,
}

/// The complete list of frames this program may send to the headset, with value limits.
///
/// Reads: battery and the auto power-off register. Writes: auto power-off (on/off flag and a
/// period of 15-60 minutes) and sidetone (firmware level 192-238). There is deliberately no
/// firmware, pairing, reset or generic "write register" path.
fn permitted(kind: u8, module: u8, body: &[u8]) -> bool {
    match (kind, module, body) {
        (KIND_READ, MODULE_POWER, [REG_BATTERY | REG_SILENCE]) => true,
        (KIND_WRITE, MODULE_POWER, [REG_SILENCE, enabled, lo, hi]) => {
            *enabled <= 1 && (900..=3600).contains(&u16::from_le_bytes([*lo, *hi]))
        }
        (KIND_WRITE, MODULE_MIC, [0x01, 0x04, 0x00, level]) => (192..=238).contains(level),
        _ => false,
    }
}

impl Headset {
    pub fn open() -> Result<Headset, String> {
        crate::gate::check()?;
        let api = HidApi::new().map_err(|e| format!("HID init failed: {e}"))?;
        let info = api
            .device_list()
            .find(|d| d.vendor_id() == VID && d.product_id() == PID && d.usage_page() == USAGE_PAGE && d.usage() == 1)
            .ok_or("BlackShark V2 Pro receiver not found (is the 2.4 GHz dongle plugged in?)")?;
        let dev = info.open_device(&api).map_err(|e| format!("could not open the headset control interface: {e}"))?;
        Ok(Headset { dev })
    }

    fn send(&self, kind: u8, module: u8, body: &[u8]) -> Result<(), String> {
        if !permitted(kind, module, body) {
            // Every frame to the headset passes through here, so this is the one place that decides
            // what can ever reach the hardware. Nothing outside the list below is ever sent.
            return Err("blocked: command is not on the headset allowlist".into());
        }
        let mut req = [0u8; REPORT_LEN];
        req[..3].copy_from_slice(&[0xFF, 0x0A, 0x00]);
        req[3..7].copy_from_slice(&[kind, 0x04, module, 0xF1]);
        req[7] = (body.len() + 1) as u8;
        req[8..8 + body.len()].copy_from_slice(body);
        self.dev.send_feature_report(&req).map_err(|e| format!("send failed: {e}"))
    }

    fn poll(&self) -> Result<[u8; REPORT_LEN], String> {
        let mut r = [0u8; REPORT_LEN];
        r[0] = 0xFF;
        let n = self.dev.get_feature_report(&mut r).map_err(|e| format!("read failed: {e}"))?;
        if n != REPORT_LEN {
            return Err(format!("short reply ({n} bytes)"));
        }
        Ok(r)
    }

    fn fresh(r: &[u8; REPORT_LEN]) -> bool {
        r[1] != 0x01 && r[3..7] == [0xFE, 0x12, 0x04, 0x1F]
    }

    /// Sends a read of `reg` and waits for the fresh reply that answers it.
    fn read_reg(&self, module: u8, reg: u8) -> Result<[u8; REPORT_LEN], String> {
        self.send(KIND_READ, module, &[reg])?;
        for _ in 0..12 {
            sleep(Duration::from_millis(100));
            let r = self.poll()?;
            if Self::fresh(&r) && r[8] == reg {
                return Ok(r);
            }
        }
        Err(NO_REPLY.into())
    }

    pub fn battery(&self) -> Result<Status, String> {
        // The battery query's body is "02 05" (length byte 02, register 05), same as Synapse sends.
        let r = self.read_reg(MODULE_POWER, REG_BATTERY)?;
        let millivolts = u16::from_be_bytes([r[12], r[13]]);
        let connected = millivolts != 0;
        let charge = match (connected, r[11]) {
            (true, 0x01..=0x03) => Charge::Discharging,
            (true, 0x06) => Charge::Full,
            (true, 0x09) => Charge::Charging,
            (_, other) => Charge::Unknown(other),
        };
        let percent = (connected && charge != Charge::Charging && r[14] <= 100).then_some(r[14]);
        Ok(Status { connected, charge, percent, millivolts })
    }

    /// Auto power-off: (enabled, minutes).
    pub fn sleep(&self) -> Result<(bool, u16), String> {
        let r = self.read_reg(MODULE_POWER, REG_SILENCE)?;
        Ok((r[9] == 1, u16::from_le_bytes([r[10], r[11]]) / 60))
    }

    /// Sets auto power-off. `minutes` of None keeps the stored period (like Synapse's off switch).
    /// Returns the value read back from the headset.
    pub fn set_sleep(&self, enabled: bool, minutes: Option<u16>) -> Result<(bool, u16), String> {
        let (_, stored) = self.sleep()?;
        let minutes = minutes.unwrap_or(stored);
        if !(15..=60).contains(&minutes) {
            return Err("auto power-off must be 15-60 minutes (Synapse's range)".into());
        }
        let secs = (minutes * 60).to_le_bytes();
        self.send(KIND_WRITE, MODULE_POWER, &[REG_SILENCE, enabled as u8, secs[0], secs[1]])?;
        sleep(Duration::from_millis(300));
        let back = self.sleep()?;
        if back != (enabled, minutes) {
            return Err(format!("read-back mismatch: wrote {enabled}/{minutes} min, headset says {}/{} min", back.0, back.1));
        }
        Ok(back)
    }

    /// Sidetone (mic monitoring): level 0-100, sent as firmware value 192 + level*46/100.
    /// The headset has no read-back for this, so the caller remembers the last value.
    pub fn set_sidetone(&self, level: u8) -> Result<(), String> {
        if level > 100 {
            return Err("sidetone level must be 0-100".into());
        }
        let fw = 192 + ((level as u32 * 46 + 50) / 100) as u8;
        self.send(KIND_WRITE, MODULE_MIC, &[0x01, 0x04, 0x00, fw])
    }

    /// Developer tool: sends ONE read command and returns every reply poll as hex.
    pub fn probe(&self, cmd: &[u8]) -> Result<Vec<String>, String> {
        if cmd.first() != Some(&KIND_READ) || cmd.len() > 20 {
            return Err("probe needs a read command in hex starting with fd".into());
        }
        let mut req = [0u8; REPORT_LEN];
        req[..3].copy_from_slice(&[0xFF, 0x0A, 0x00]);
        req[3..3 + cmd.len()].copy_from_slice(cmd);
        self.dev.send_feature_report(&req).map_err(|e| format!("send failed: {e}"))?;
        let mut lines = Vec::new();
        for _ in 0..8 {
            sleep(Duration::from_millis(100));
            let r = self.poll()?;
            lines.push(r[..24].iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "));
        }
        Ok(lines)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_only_the_known_reads() {
        assert!(permitted(KIND_READ, MODULE_POWER, &[REG_BATTERY]));
        assert!(permitted(KIND_READ, MODULE_POWER, &[REG_SILENCE]));
        assert!(!permitted(KIND_READ, MODULE_POWER, &[0x42]));
        assert!(!permitted(KIND_READ, 0x01, &[REG_BATTERY]));
        assert!(!permitted(KIND_READ, MODULE_POWER, &[REG_BATTERY, 0x00]));
    }

    #[test]
    fn auto_off_writes_are_range_checked() {
        let ok = |on: u8, secs: u16| {
            let b = secs.to_le_bytes();
            permitted(KIND_WRITE, MODULE_POWER, &[REG_SILENCE, on, b[0], b[1]])
        };
        assert!(ok(1, 900) && ok(0, 3600) && ok(1, 1800));
        assert!(!ok(1, 899) && !ok(1, 3601) && !ok(2, 900) && !ok(1, 0));
    }

    #[test]
    fn sidetone_writes_are_range_checked() {
        assert!(permitted(KIND_WRITE, MODULE_MIC, &[0x01, 0x04, 0x00, 192]));
        assert!(permitted(KIND_WRITE, MODULE_MIC, &[0x01, 0x04, 0x00, 238]));
        assert!(!permitted(KIND_WRITE, MODULE_MIC, &[0x01, 0x04, 0x00, 191]));
        assert!(!permitted(KIND_WRITE, MODULE_MIC, &[0x01, 0x04, 0x00, 239]));
        assert!(!permitted(KIND_WRITE, MODULE_MIC, &[0x02, 0x04, 0x00, 200]));
    }

    #[test]
    fn nothing_else_can_be_written() {
        for module in 0..=0xFFu8 {
            for reg in 0..=0xFFu8 {
                let body = [reg, 1, 0x84, 0x03];
                let known = module == MODULE_POWER && reg == REG_SILENCE;
                assert_eq!(permitted(KIND_WRITE, module, &body), known, "module {module:#x} reg {reg:#x}");
            }
        }
        assert!(!permitted(0x00, MODULE_POWER, &[REG_BATTERY]));
    }
}
