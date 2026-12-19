//! Every pacing limit in one place, so they can be fine-tuned without touching the logic.
//!
//! Each value has a default and a hard range. The ranges are the safety floor and ceiling: a
//! value outside its range is refused (Canal exits with code 2 and does not start), so no tuning
//! can push the headset or the audio stack faster than is known to be safe, or make a control so
//! slow that it stops being usable.
//!
//! Values are set once, at start-up, with `--tune name=value` (repeatable). They cannot be changed
//! while Canal runs and nothing that talks to Canal can reach them, so a hijacked web page cannot
//! loosen the limits. The grace time of every control is reported by `/api/controls` as
//! `settle_ms`, which shows what is in effect.

use std::sync::OnceLock;
use std::time::Duration;

pub struct Knob {
    pub name: &'static str,
    pub default: u64,
    pub min: u64,
    pub max: u64,
}

const fn knob(name: &'static str, default: u64, min: u64, max: u64) -> Knob {
    Knob { name, default, min, max }
}

// Positions in `KNOBS`. Kept next to the table so the two cannot drift apart (a test checks it).
const SLIDER_MS: usize = 0;
const EQ_MS: usize = 1;
const SWITCH_MS: usize = 2;
const SPATIAL_MS: usize = 3;
const PRESET_MS: usize = 4;
const HID_MS: usize = 5;
const EQ_RESET_MS: usize = 6;
const SWITCHES_PER_WINDOW: usize = 7;
const SWITCH_WINDOW_S: usize = 8;
const CHANGES_PER_SECOND: usize = 9;
const FAILURES_BEFORE_REST: usize = 10;
const REST_S: usize = 11;
const COOL_PER_MIN: usize = 12;
const WARM_AT: usize = 13;
const HOT_AT: usize = 14;
const HOLD_AT: usize = 15;
const WARM_GAP_MS: usize = 16;
const HOT_GAP_MS: usize = 17;
const HOLD_S: usize = 18;
const EAGER_MS: usize = 19;

/// Grace times and gaps are in milliseconds, windows, rests and holds in seconds, the rest are
/// counts.
pub const KNOBS: [Knob; 20] = [
    // Grace time after a change, per kind of control. Sliders stay draggable at about 12 a second.
    knob("slider_ms", 80, 40, 500),
    knob("eq_ms", 150, 60, 1000),
    knob("switch_ms", 500, 250, 3000),
    knob("spatial_ms", 800, 400, 5000), // reloads the room and the whole effect chain
    knob("preset_ms", 1000, 600, 5000), // reloads the effect chain (mic presets also reset the mic EQ)
    knob("hid_ms", 1000, 600, 10_000),  // written to the headset's own memory, which has limited endurance
    knob("eq_reset_ms", 1000, 600, 5000),
    // Shared budgets.
    knob("switches_per_window", 12, 2, 20),
    knob("switch_window_s", 5, 2, 30),
    knob("changes_per_second", 12, 4, 24),
    // After this many engine failures in a row, the THX engine is left alone for a while.
    knob("failures_before_rest", 3, 2, 10),
    knob("rest_s", 10, 5, 60),
    // The ladder for someone who keeps on: see `Governor` in controls.rs. Heat drains at this
    // rate, and the three thresholds cannot cross because their ranges do not overlap.
    knob("cool_per_min", 60, 30, 120),
    knob("warm_at", 12, 10, 15),
    knob("hot_at", 18, 16, 23),
    knob("hold_at", 28, 24, 60),
    knob("warm_gap_ms", 1200, 600, 5000),
    knob("hot_gap_ms", 2000, 1200, 8000),
    knob("hold_s", 8, 3, 30),
    // How soon after a wait ends another change counts as pushing.
    knob("eager_ms", 600, 300, 1500),
];

pub struct Tuning {
    values: [u64; KNOBS.len()],
    given: [bool; KNOBS.len()],
}

impl Tuning {
    pub fn standard() -> Tuning {
        let mut values = [0; KNOBS.len()];
        for (v, k) in values.iter_mut().zip(KNOBS.iter()) {
            *v = k.default;
        }
        Tuning { values, given: [false; KNOBS.len()] }
    }

    /// Applies one `name=value` setting. Refuses unknown names, repeats, anything that is not
    /// plain digits, and values outside the knob's range.
    pub fn apply(&mut self, spec: &str) -> Result<(), String> {
        let (name, value) = spec.split_once('=').ok_or("expected name=value")?;
        let i = KNOBS.iter().position(|k| k.name == name).ok_or_else(|| format!("unknown setting {name}"))?;
        if self.given[i] {
            return Err(format!("{name} was given twice"));
        }
        if value.is_empty() || value.len() > 6 || !value.bytes().all(|b| b.is_ascii_digit()) {
            return Err(format!("{name} needs a whole number"));
        }
        let n: u64 = value.parse().map_err(|_| format!("{name} needs a whole number"))?;
        let k = &KNOBS[i];
        if n < k.min || n > k.max {
            return Err(format!("{name} must be between {} and {}", k.min, k.max));
        }
        self.values[i] = n;
        self.given[i] = true;
        Ok(())
    }

    fn ms(&self, i: usize) -> Duration {
        Duration::from_millis(self.values[i])
    }

    pub fn slider(&self) -> Duration {
        self.ms(SLIDER_MS)
    }
    pub fn eq(&self) -> Duration {
        self.ms(EQ_MS)
    }
    pub fn switch(&self) -> Duration {
        self.ms(SWITCH_MS)
    }
    pub fn spatial(&self) -> Duration {
        self.ms(SPATIAL_MS)
    }
    pub fn preset(&self) -> Duration {
        self.ms(PRESET_MS)
    }
    pub fn hid(&self) -> Duration {
        self.ms(HID_MS)
    }
    pub fn eq_reset(&self) -> Duration {
        self.ms(EQ_RESET_MS)
    }
    pub fn switches_per_window(&self) -> usize {
        self.values[SWITCHES_PER_WINDOW] as usize
    }
    pub fn switch_window(&self) -> Duration {
        Duration::from_secs(self.values[SWITCH_WINDOW_S])
    }
    pub fn changes_per_second(&self) -> usize {
        self.values[CHANGES_PER_SECOND] as usize
    }
    pub fn failures_before_rest(&self) -> u8 {
        self.values[FAILURES_BEFORE_REST] as u8
    }
    pub fn rest(&self) -> Duration {
        Duration::from_secs(self.values[REST_S])
    }
    pub fn cooling_per_second(&self) -> f64 {
        self.values[COOL_PER_MIN] as f64 / 60.0
    }
    pub fn warm_at(&self) -> f64 {
        self.values[WARM_AT] as f64
    }
    pub fn hot_at(&self) -> f64 {
        self.values[HOT_AT] as f64
    }
    pub fn hold_at(&self) -> f64 {
        self.values[HOLD_AT] as f64
    }
    pub fn warm_gap(&self) -> Duration {
        self.ms(WARM_GAP_MS)
    }
    pub fn hot_gap(&self) -> Duration {
        self.ms(HOT_GAP_MS)
    }
    pub fn eager(&self) -> Duration {
        self.ms(EAGER_MS)
    }
    pub fn hold(&self) -> Duration {
        Duration::from_secs(self.values[HOLD_S])
    }
}

static IN_EFFECT: OnceLock<Tuning> = OnceLock::new();

/// Fixes the values for the life of the process. Only `main` calls this, once, at start-up.
pub fn init(t: Tuning) {
    let _ = IN_EFFECT.set(t);
}

/// The values in effect: those given at start-up, or the defaults.
pub fn get() -> &'static Tuning {
    IN_EFFECT.get_or_init(Tuning::standard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_consistent() {
        for k in KNOBS.iter() {
            assert!(k.min <= k.default && k.default <= k.max, "{}: default outside its own range", k.name);
            assert!(k.min > 0, "{}: a zero would switch the limit off", k.name);
            assert_eq!(KNOBS.iter().filter(|o| o.name == k.name).count(), 1, "{} appears twice", k.name);
            assert!(!k.name.is_empty() && k.name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'), "{}", k.name);
        }
        // The accessors read the positions they claim to.
        let t = Tuning::standard();
        assert_eq!(t.slider(), Duration::from_millis(80));
        assert_eq!(t.eq(), Duration::from_millis(150));
        assert_eq!(t.switch(), Duration::from_millis(500));
        assert_eq!(t.spatial(), Duration::from_millis(800));
        assert_eq!(t.preset(), Duration::from_millis(1000));
        assert_eq!(t.hid(), Duration::from_millis(1000));
        assert_eq!(t.eq_reset(), Duration::from_millis(1000));
        assert_eq!(t.switches_per_window(), 12);
        assert_eq!(t.switch_window(), Duration::from_secs(5));
        assert_eq!(t.changes_per_second(), 12);
        assert_eq!(t.failures_before_rest(), 3);
        assert_eq!(t.rest(), Duration::from_secs(10));
        assert_eq!(t.cooling_per_second(), 1.0);
        assert_eq!((t.warm_at(), t.hot_at(), t.hold_at()), (12.0, 18.0, 28.0));
        assert_eq!((t.warm_gap(), t.hot_gap(), t.hold()), (Duration::from_millis(1200), Duration::from_millis(2000), Duration::from_secs(8)));
        assert_eq!(t.eager(), Duration::from_millis(600));
    }

    #[test]
    fn every_knob_accepts_its_limits_and_nothing_beyond() {
        for k in KNOBS.iter() {
            let mut t = Tuning::standard();
            assert!(t.apply(&format!("{}={}", k.name, k.min)).is_ok(), "{} at its minimum", k.name);
            let mut t = Tuning::standard();
            assert!(t.apply(&format!("{}={}", k.name, k.max)).is_ok(), "{} at its maximum", k.name);
            let mut t = Tuning::standard();
            assert!(t.apply(&format!("{}={}", k.name, k.min - 1)).is_err(), "{} below its minimum", k.name);
            let mut t = Tuning::standard();
            assert!(t.apply(&format!("{}={}", k.name, k.max + 1)).is_err(), "{} above its maximum", k.name);
        }
    }

    #[test]
    fn a_setting_takes_effect() {
        let mut t = Tuning::standard();
        t.apply("spatial_ms=1500").unwrap();
        t.apply("changes_per_second=8").unwrap();
        assert_eq!(t.spatial(), Duration::from_millis(1500));
        assert_eq!(t.changes_per_second(), 8);
        assert_eq!(t.switch(), Duration::from_millis(500), "others keep their defaults");
    }

    #[test]
    fn odd_input_is_refused() {
        for bad in ["", "=", "slider_ms", "slider_ms=", "=80", "nope=80", "slider_ms=-80", "slider_ms=+80", "slider_ms=8 0", "slider_ms= 80", "slider_ms=0x50", "slider_ms=1e2", "slider_ms=80.0", "slider_ms=99999999999999999999", "slider_ms=0000000100", "SLIDER_MS=80", "slider_ms==80", "slider_ms=80=90", "slider_ms\u{0}=80"] {
            let mut t = Tuning::standard();
            assert!(t.apply(bad).is_err(), "{bad:?} was accepted");
        }
    }

    #[test]
    fn a_setting_given_twice_is_refused() {
        let mut t = Tuning::standard();
        t.apply("slider_ms=100").unwrap();
        assert!(t.apply("slider_ms=100").is_err());
        assert!(t.apply("eq_ms=200").is_ok(), "other settings are unaffected");
    }
}
