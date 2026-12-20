//! The table of everything the headset can be asked to do, and the glue that reads and writes
//! each item through the right channel (HID for headset hardware, the THX DLL for audio effects).
//!
//! `App` owns all device state and is only ever used from the one worker thread (COM and the THX
//! DLL are initialised on that thread). Nothing is polled in the background: every call is the
//! direct result of a request.

use crate::headset::{self, Headset};
use crate::json::{self, Json};
use crate::thx::Thx;
use crate::tuning;
use std::collections::VecDeque;
use std::{thread::sleep, time::Duration, time::Instant};

// Every pacing number (grace times, the per-second cap, the switch budget, the engine rest) lives
// in `tuning.rs`, with its safe range. Switches and presets reload parts of the audio chain, so
// they share a budget across all controls; sliders do not count against it and are paced by their
// own short grace time instead.

/// Why a request was not carried out. `retry_after_ms` is only set for a throttle, meaning the
/// same request would be accepted after that long; a request that is wrong or that failed has none.
#[derive(Debug)]
pub struct Fail {
    pub message: String,
    pub retry_after_ms: Option<u64>,
}

impl From<String> for Fail {
    fn from(message: String) -> Fail {
        Fail { message, retry_after_ms: None }
    }
}

impl From<&str> for Fail {
    fn from(message: &str) -> Fail {
        Fail::from(message.to_string())
    }
}

/// A throttle: rounds the wait up so a client that waits exactly this long is always accepted.
fn wait(message: impl Into<String>, d: Duration) -> Fail {
    Fail { message: message.into(), retry_after_ms: Some((d.as_millis() as u64 + 1).max(1)) }
}

/// How a control is paced. `settle` is the grace time: after a change is accepted, the same
/// control refuses further changes for this long so the driver or the headset can finish applying
/// it. It is also sent to clients (`settle_ms`) so a UI can wait instead of being refused.
#[derive(Clone, Copy)]
struct Limits {
    settle: Duration,
    /// Counts toward the shared switch budget (toggles and presets, not sliders).
    discrete: bool,
    /// Stored by the headset itself rather than by the audio engine.
    hid: bool,
}

fn limits(c: &Control) -> Limits {
    let t = tuning::get();
    let hid = App::is_hid(c);
    let settle = if hid {
        t.hid() // written to the headset's own memory
    } else if c.id == "spatial" {
        t.spatial() // reloads the room and the whole effect chain
    } else {
        match c.kind {
            Kind::Choice => t.preset(),
            Kind::Toggle => t.switch(),
            Kind::Eq => t.eq(),
            Kind::Slider { .. } => t.slider(),
        }
    };
    Limits { settle, discrete: !hid && matches!(c.kind, Kind::Toggle | Kind::Choice), hid }
}

impl Limits {
    /// Changes the ladder spaces out: whatever reloads the effect chain or writes to the headset.
    fn heavy(&self) -> bool {
        self.discrete || self.hid
    }

    /// What one such change adds to the heat: more for those that take a full second to apply.
    fn weight(&self) -> f64 {
        if self.settle >= Duration::from_secs(1) { 1.5 } else { 1.0 }
    }
}

/// The equalizer reset is a heavier operation than a single band change, so it has its own pace.
fn eq_reset_limits() -> Limits {
    Limits { settle: tuning::get().eq_reset(), discrete: true, hid: false }
}

/// What a slider or equalizer change adds to the heat. Heavier changes add 1 or more.
const SLIDER_HEAT: f64 = 0.1;

/// How hard the ladder is pressing, for a client to show.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pace {
    /// 0 as normal, 1 and 2 slowed, 3 held: nothing is accepted for a while.
    pub level: u8,
    /// How long until another switch, preset or headset setting is accepted (at 3, anything).
    pub hold: Duration,
}

/// Protects the headset and the Windows audio stack from a runaway or hostile client. It never
/// changes what a request means; it only refuses to go faster than the hardware should be driven.
/// A refused request costs nothing: it neither starts a control's grace time nor uses up budget,
/// so hammering a control cannot keep it locked.
///
/// On top of the fixed limits there is a ladder for someone who will not stop. Every change adds
/// heat, which drains away steadily. Ordinary use drains as fast as it arrives. Keeping on faster
/// than that climbs: first switches must be further apart, then further still, and at the top
/// everything is held for a few seconds. Someone slowed who presses again the moment they are
/// let is pushing: their changes add more heat and the wait drains nothing, so the climb goes
/// on. Someone slowed who takes a breath first cools as anyone does, and is soon let off.
struct Governor {
    recent: VecDeque<Instant>,
    switches: VecDeque<Instant>,
    last: Vec<(&'static str, Instant)>,
    failures: u8,
    cooldown_until: Option<Instant>,
    heat: f64,
    /// When `heat` was last drained up to.
    cooled: Instant,
    /// The last accepted switch, preset or headset setting, and the step of the ladder it left
    /// things on. The step sets how long the next one has to wait, however much heat drains
    /// meanwhile.
    last_heavy: Option<Instant>,
    step: u8,
    held_until: Option<Instant>,
}

impl Governor {
    fn new() -> Governor {
        Governor {
            recent: VecDeque::new(),
            switches: VecDeque::new(),
            last: Vec::new(),
            failures: 0,
            cooldown_until: None,
            heat: 0.0,
            cooled: Instant::now(),
            last_heavy: None,
            step: 0,
            held_until: None,
        }
    }

    fn cool(&mut self, now: Instant) {
        let quiet = now.saturating_duration_since(self.cooled);
        self.heat = (self.heat - quiet.as_secs_f64() * tuning::get().cooling_per_second()).max(0.0);
        self.cooled = self.cooled.max(now);
    }

    fn rung(&self) -> u8 {
        let t = tuning::get();
        u8::from(self.heat >= t.warm_at()) + u8::from(self.heat >= t.hot_at())
    }

    /// How far apart the ladder wants switches on a given step.
    fn gap(step: u8) -> Duration {
        match step {
            0 => Duration::ZERO,
            1 => tuning::get().warm_gap(),
            _ => tuning::get().hot_gap(),
        }
    }

    /// How much longer a switch has to wait on the ladder.
    fn gap_left(&self, now: Instant) -> Duration {
        let gap = Self::gap(self.step);
        self.last_heavy.map_or(Duration::ZERO, |last| gap.saturating_sub(now.saturating_duration_since(last)))
    }

    fn pace_at(&mut self, now: Instant) -> Pace {
        if let Some(until) = self.held_until.filter(|&until| now < until) {
            return Pace { level: 3, hold: until - now };
        }
        self.cool(now);
        let hold = self.gap_left(now);
        let level = if hold.is_zero() { self.rung() } else { self.rung().max(self.step) };
        Pace { level, hold }
    }

    /// Decides whether a change may go ahead right now.
    fn admit(&mut self, id: &'static str, l: Limits) -> Result<(), Fail> {
        self.admit_at(id, l, Instant::now())
    }

    fn admit_at(&mut self, id: &'static str, l: Limits, now: Instant) -> Result<(), Fail> {
        let t = tuning::get();
        if let Some(until) = self.held_until.filter(|&until| now < until) {
            return Err(wait("too many changes at once: letting the headset catch up", until - now));
        }
        if !l.hid {
            if let Some(until) = self.cooldown_until {
                if now < until {
                    return Err(wait(format!("the audio engine is resting after repeated errors, try again in {} s", (until - now).as_secs() + 1), until - now));
                }
                self.cooldown_until = None;
                self.failures = 0;
            }
        }
        if let Some((_, t)) = self.last.iter().find(|(i, _)| *i == id) {
            let since = now.saturating_duration_since(*t);
            if since < l.settle {
                return Err(wait("this control is still applying the last change", l.settle - since));
            }
        }
        while self.recent.front().map_or(false, |t| now.duration_since(*t) > Duration::from_secs(1)) {
            self.recent.pop_front();
        }
        if self.recent.len() >= t.changes_per_second() {
            let oldest = *self.recent.front().expect("not empty");
            return Err(wait("too many changes per second, slow down", Duration::from_secs(1).saturating_sub(now.duration_since(oldest))));
        }
        let heavy = l.heavy();
        self.cool(now);
        if heavy {
            let left = self.gap_left(now);
            if !left.is_zero() {
                return Err(wait("changes are being slowed down", left));
            }
        }
        if l.discrete {
            let window = t.switch_window();
            while self.switches.front().map_or(false, |at| now.duration_since(*at) > window) {
                self.switches.pop_front();
            }
            if self.switches.len() >= t.switches_per_window() {
                let oldest = *self.switches.front().expect("not empty");
                return Err(wait("too many switches in a short time, slow down", window.saturating_sub(now.duration_since(oldest))));
            }
            self.switches.push_back(now);
        }
        self.recent.push_back(now);
        self.last.retain(|(i, _)| *i != id);
        self.last.push((id, now));

        // Pushing: slowed, and back again the moment the wait ran out.
        let gap = Self::gap(self.step);
        let pushing = heavy && self.step > 0 && self.last_heavy.map_or(false, |last| now.saturating_duration_since(last) < gap + t.eager());
        self.heat += match (heavy, pushing) {
            (false, _) => SLIDER_HEAT,
            (true, false) => l.weight(),
            // More for each step, and what drained during the wait is put back.
            (true, true) => l.weight() * f64::from(1 + self.step) + gap.as_secs_f64() * t.cooling_per_second(),
        };
        if heavy {
            self.last_heavy = Some(now);
            self.step = self.rung();
        }
        if self.heat >= t.hold_at() {
            let until = now + t.hold();
            self.held_until = Some(until);
            // Still watchful when the hold ends, and the hold itself drains nothing.
            self.heat = t.warm_at();
            self.step = 0;
            self.cooled = until;
        }
        Ok(())
    }

    /// Records how an engine change went. Bad input from a client is not the engine's fault.
    fn settled(&mut self, hid: bool, result: &Result<(), String>) {
        if hid {
            return;
        }
        match result {
            Ok(()) => self.failures = 0,
            Err(e) if is_input_error(e) => {}
            Err(_) => {
                self.failures += 1;
                let t = tuning::get();
                if self.failures >= t.failures_before_rest() {
                    self.cooldown_until = Some(Instant::now() + t.rest());
                }
            }
        }
    }
}

/// True for errors that mean "the request was wrong", as opposed to "the device misbehaved".
fn is_input_error(e: &str) -> bool {
    ["expected ", "value must be", "invalid name", "not one of"].iter().any(|p| e.starts_with(p))
}

pub enum Kind {
    Toggle,
    Slider { min: f64, max: f64, step: f64 },
    Choice,
    Eq,
}

enum Src {
    Bool(&'static str, &'static str),
    Int(&'static str, &'static str),
    Float(&'static str, &'static str),
    /// Named choice: getter returns {"name":..}; the list function returns {<list_key>:[..]}.
    Name { get: &'static str, set: &'static str, list: &'static str, list_key: &'static str },
    /// 10-band EQ: {"eq":[10 numbers]}. Optional reset function.
    Eq { get: &'static str, set: &'static str, reset: Option<&'static str> },
    SleepOn,
    SleepMinutes,
    Sidetone,
}

pub struct Control {
    pub id: &'static str,
    pub group: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    src: Src,
}

const fn toggle(id: &'static str, group: &'static str, label: &'static str, get: &'static str, set: &'static str) -> Control {
    Control { id, group, label, kind: Kind::Toggle, src: Src::Bool(get, set) }
}
const fn level(id: &'static str, group: &'static str, label: &'static str, get: &'static str, set: &'static str) -> Control {
    Control { id, group, label, kind: Kind::Slider { min: 0.0, max: 100.0, step: 1.0 }, src: Src::Int(get, set) }
}

const SOUND: &str = "Sound";
const MIC: &str = "Microphone";
const HEADSET: &str = "Headset";

pub static CONTROLS: &[Control] = &[
    // ---- sound (THX) ----
    toggle("spatial", SOUND, "THX Spatial Audio", "GetRenderSpatialProcessing", "SetRenderSpatialProcessing"),
    level("volume", SOUND, "Headset volume", "GetRenderVolume", "SetRenderVolume"),
    toggle("mute", SOUND, "Mute headset", "GetRenderMute", "SetRenderMute"),
    toggle("bass_boost", SOUND, "Bass Boost", "GetRenderBassBoost", "SetRenderBassBoost"),
    level("bass_boost_level", SOUND, "Bass Boost level", "GetRenderBassBoostLevel", "SetRenderBassBoostLevel"),
    toggle("normalization", SOUND, "Sound Normalization", "GetRenderNormalization", "SetRenderNormalization"),
    level("normalization_level", SOUND, "Sound Normalization level", "GetRenderNormalizationLevel", "SetRenderNormalizationLevel"),
    toggle("voice_clarity", SOUND, "Voice Clarity", "GetRenderVocalClarity", "SetRenderVocalClarity"),
    level("voice_clarity_level", SOUND, "Voice Clarity level", "GetRenderVocalClarityLevel", "SetRenderVocalClarityLevel"),
    Control {
        id: "preset",
        group: SOUND,
        label: "Sound preset",
        kind: Kind::Choice,
        src: Src::Name { get: "GetRenderPreset", set: "SetRenderPreset", list: "GetRenderPresetList", list_key: "presets" },
    },
    Control { id: "eq", group: SOUND, label: "Equalizer", kind: Kind::Eq, src: Src::Eq { get: "GetRenderEQGains", set: "SetRenderEQGains", reset: Some("ResetRenderEQGains") } },
    // ---- microphone (THX + Windows capture volume) ----
    level("mic_volume", MIC, "Mic volume", "GetCaptureVolumeBySystem", "SetCaptureVolumeBySystem"),
    toggle("mic_mute", MIC, "Mute mic", "GetCaptureMuteBySystem", "SetCaptureMuteBySystem"),
    toggle("vocal_clarity", MIC, "Vocal Clarity", "GetCaptureVocalClarity", "SetCaptureVocalClarity"),
    level("vocal_clarity_level", MIC, "Vocal Clarity level", "GetCaptureVocalClarityLevel", "SetCaptureVocalClarityLevel"),
    toggle("noise_cancel", MIC, "Noise Cancellation", "GetCaptureNoiseReduction", "SetCaptureNoiseReduction"),
    level("noise_cancel_level", MIC, "Noise Cancellation level", "GetCaptureNoiseReductionLevel", "SetCaptureNoiseReductionLevel"),
    toggle("voice_gate", MIC, "Voice Gate", "GetCaptureVoiceGate", "SetCaptureVoiceGate"),
    Control {
        id: "voice_gate_level",
        group: MIC,
        label: "Voice Gate threshold (dB)",
        kind: Kind::Slider { min: -80.0, max: -10.0, step: 1.0 },
        src: Src::Float("GetCaptureVoiceGateLevel", "SetCaptureVoiceGateLevel"),
    },
    toggle("mic_normalization", MIC, "Volume Normalization", "GetCaptureNormalization", "SetCaptureNormalization"),
    level("mic_normalization_level", MIC, "Volume Normalization level", "GetCaptureNormalizationLevel", "SetCaptureNormalizationLevel"),
    toggle("mic_eq", MIC, "Mic Equalizer", "GetCaptureEQ", "SetCaptureEQ"),
    Control {
        id: "mic_preset",
        group: MIC,
        label: "Mic EQ preset",
        kind: Kind::Choice,
        src: Src::Name { get: "GetCapturePreset", set: "SetCapturePreset", list: "GetCapturePresetList", list_key: "list" },
    },
    Control { id: "mic_eq_gains", group: MIC, label: "Mic Equalizer bands", kind: Kind::Eq, src: Src::Eq { get: "GetCaptureEQGains", set: "SetCaptureEQGains", reset: None } },
    // ---- headset hardware (HID) ----
    Control { id: "sidetone", group: HEADSET, label: "Sidetone (hear your own voice)", kind: Kind::Slider { min: 0.0, max: 100.0, step: 1.0 }, src: Src::Sidetone },
    Control { id: "auto_off", group: HEADSET, label: "Auto power-off", kind: Kind::Toggle, src: Src::SleepOn },
    Control { id: "auto_off_minutes", group: HEADSET, label: "Auto power-off after (min)", kind: Kind::Slider { min: 15.0, max: 60.0, step: 1.0 }, src: Src::SleepMinutes },
];

pub struct App {
    thx: Option<Thx>,
    /// Sidetone has no read-back in the headset, so the last value we sent is remembered.
    sidetone: Option<u8>,
    governor: Governor,
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

fn number_in(v: &Json, min: f64, max: f64) -> Result<f64, String> {
    let n = v.as_f64().ok_or("expected a number")?;
    if !n.is_finite() || n < min || n > max {
        return Err(format!("value must be between {min} and {max}"));
    }
    Ok(n)
}

/// Checks a value against the control's own rules without touching any device, so a bad request
/// is refused before the headset or the audio engine is involved at all.
fn validate(c: &Control, v: &Json) -> Result<(), String> {
    match (&c.src, &c.kind) {
        (Src::Bool(..) | Src::SleepOn, _) => v.as_bool().map(|_| ()).ok_or_else(|| "expected true or false".to_string()),
        (Src::Int(..) | Src::Float(..), Kind::Slider { min, max, .. }) => number_in(v, *min, *max).map(|_| ()),
        (Src::SleepMinutes, _) => number_in(v, 15.0, 60.0).map(|_| ()),
        (Src::Sidetone, _) => number_in(v, 0.0, 100.0).map(|_| ()),
        (Src::Name { .. }, _) => plain_name(v.as_str().ok_or("expected a name")?).map(|_| ()),
        (Src::Eq { .. }, _) => {
            let bands = v.as_array().filter(|a| a.len() == 10).ok_or("expected 10 EQ values")?;
            bands.iter().try_for_each(|b| number_in(b, -12.0, 12.0).map(|_| ()))
        }
        _ => Ok(()),
    }
}

/// Room used when the engine's own room is blank. It is one the engine lists, so it is safe to
/// pass back, and it is a small, dry room that stays close to the Game Mode preset's.
const FALLBACK_ROOM: &str = "DryStudio";

/// True when `GetRenderRoom` answered with an empty room name. A reply that cannot be read is
/// not treated as blank: guessing would mean changing a room that may be fine.
fn room_is_blank(reply: &str) -> bool {
    Json::parse(reply).ok().and_then(|j| j.get("name").and_then(Json::as_str).map(str::is_empty)).unwrap_or(false)
}

/// Whether `FALLBACK_ROOM` appears in the engine's room list reply.
fn fallback_is_listed(list_reply: &str) -> bool {
    Json::parse(list_reply).ok().map_or(false, |j| j.get("rooms").and_then(Json::as_array).map_or(false, |a| a.iter().any(|r| r.as_str() == Some(FALLBACK_ROOM))))
}

/// With a blank room, the engine writes unset memory (room sizes near 1e29) into the audio
/// driver's configuration every time spatial audio is switched on, and the live effect can then
/// stop following changes until Windows Audio restarts. Setting a valid room first prevents it.
/// Best effort: if anything here fails, attaching goes on as before.
fn repair_blank_room(t: &Thx) {
    let blank = t.call_string("GetRenderRoom").map_or(false, |r| room_is_blank(&r));
    if blank && t.call_string("GetRenderRoomList").map_or(false, |l| fallback_is_listed(&l)) {
        let _ = t.set_string("SetRenderRoom", FALLBACK_ROOM);
        sleep(Duration::from_millis(300));
    }
}

/// Preset / room names are passed to the DLL as text, so only plain names are accepted.
fn plain_name(s: &str) -> Result<&str, String> {
    let ok = !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '&' | '.'));
    if ok { Ok(s) } else { Err("invalid name".into()) }
}

impl App {
    pub fn new() -> App {
        App { thx: None, sidetone: None, governor: Governor::new() }
    }

    /// Lets go of the audio device cleanly (the engine is told to release it) before the process ends.
    pub fn shutdown(&mut self) {
        self.thx = None;
    }

    /// THX is loaded on first use, so a bridge that is never asked for effects never loads it.
    fn thx(&mut self) -> Result<&Thx, String> {
        if self.thx.is_none() {
            let t = Thx::open()?;
            repair_blank_room(&t);
            self.thx = Some(t);
        }
        Ok(self.thx.as_ref().expect("just opened"))
    }

    fn get_thx(&mut self, c: &Control) -> Result<String, String> {
        let t = self.thx()?;
        match &c.src {
            Src::Bool(g, _) => Ok(t.call_bool(g)?.to_string()),
            Src::Int(g, _) => Ok(t.call_int(g)?.to_string()),
            Src::Float(g, _) => Ok(json::num(round2(t.call_float(g)? as f64))),
            Src::Name { get, .. } => {
                let j = Json::parse(&t.call_string(get)?)?;
                j.get("name").and_then(Json::as_str).map(json::quote).ok_or_else(|| "no name in reply".to_string())
            }
            Src::Eq { get, .. } => {
                let j = Json::parse(&t.call_string(get)?)?;
                let bands = j.get("eq").and_then(Json::as_array).ok_or("no EQ data in reply")?;
                let list: Vec<String> = bands.iter().filter_map(Json::as_f64).map(|b| json::num(round2(b))).collect();
                Ok(format!("[{}]", list.join(",")))
            }
            _ => Err("not a THX control".into()),
        }
    }

    fn set_thx(&mut self, c: &Control, v: &Json) -> Result<(), String> {
        let t = self.thx()?;
        let accepted = match (&c.src, &c.kind) {
            (Src::Bool(_, s), _) => t.set_bool(s, v.as_bool().ok_or("expected true or false")?)?,
            (Src::Int(_, s), Kind::Slider { min, max, .. }) => t.set_int(s, number_in(v, *min, *max)?.round() as i32)?,
            (Src::Float(_, s), Kind::Slider { min, max, .. }) => t.set_float(s, number_in(v, *min, *max)? as f32)?,
            (Src::Name { set, list, list_key, .. }, _) => {
                // Only names the engine itself lists are ever passed on: an unknown name makes
                // the DLL throw a C++ exception, which would take the whole bridge down.
                let name = plain_name(v.as_str().ok_or("expected a name")?)?;
                let listed = Json::parse(&t.call_string(list)?)?;
                let known = listed.get(list_key).and_then(Json::as_array).map_or(false, |a| a.iter().any(|x| x.as_str() == Some(name)));
                if !known {
                    return Err("not one of the available choices".into());
                }
                t.set_string(set, name)?
            }
            (Src::Eq { set, .. }, _) => {
                let bands = v.as_array().filter(|a| a.len() == 10).ok_or("expected 10 EQ values")?;
                let mut out = Vec::with_capacity(10);
                for b in bands {
                    out.push(json::num(round2(number_in(b, -12.0, 12.0)?)));
                }
                // A bare array, exactly as Synapse sends it. The `{"eq":[..]}` wrapper is only what
                // the getters reply with; sending it back makes the DLL throw and kills the bridge.
                t.set_string(set, &format!("[{}]", out.join(",")))?
            }
            _ => return Err("not a THX control".into()),
        };
        if accepted { Ok(()) } else { Err("the THX engine rejected the value".into()) }
    }

    fn get_hid(&mut self, c: &Control) -> Result<String, String> {
        match &c.src {
            Src::SleepOn => Ok(Headset::open()?.sleep()?.0.to_string()),
            Src::SleepMinutes => Ok(Headset::open()?.sleep()?.1.to_string()),
            Src::Sidetone => Ok(self.sidetone.map_or("null".to_string(), |v| v.to_string())),
            _ => Err("not a headset control".into()),
        }
    }

    fn set_hid(&mut self, c: &Control, v: &Json) -> Result<(), String> {
        match &c.src {
            Src::SleepOn => {
                Headset::open()?.set_sleep(v.as_bool().ok_or("expected true or false")?, None)?;
            }
            Src::SleepMinutes => {
                let m = number_in(v, 15.0, 60.0)?.round() as u16;
                let hs = Headset::open()?;
                let (enabled, _) = hs.sleep()?;
                hs.set_sleep(enabled, Some(m))?;
            }
            Src::Sidetone => {
                let level = number_in(v, 0.0, 100.0)?.round() as u8;
                Headset::open()?.set_sidetone(level)?;
                self.sidetone = Some(level);
            }
            _ => return Err("not a headset control".into()),
        }
        Ok(())
    }

    fn is_hid(c: &Control) -> bool {
        matches!(c.src, Src::SleepOn | Src::SleepMinutes | Src::Sidetone)
    }

    fn get(&mut self, c: &Control) -> Result<String, String> {
        if Self::is_hid(c) { self.get_hid(c) } else { self.get_thx(c) }
    }

    /// Where the ladder stands, to send along with the answer to a change.
    pub fn pace(&mut self) -> Pace {
        self.governor.pace_at(Instant::now())
    }

    /// Applies a value, then returns the value read back (what the headset really holds now).
    pub fn set(&mut self, id: &str, v: &Json) -> Result<String, Fail> {
        let c = CONTROLS.iter().find(|c| c.id == id).ok_or("unknown control")?;
        // A wrong value is refused before the governor, so a stream of bad requests cannot use up
        // a control's grace time or the shared budget, and never reaches a device either.
        validate(c, v)?;
        let l = limits(c);
        self.governor.admit(c.id, l)?;
        let applied = if l.hid { self.set_hid(c, v) } else { self.apply_thx(c, v) };
        self.governor.settled(l.hid, &applied);
        applied?;
        sleep(Duration::from_millis(120));
        Ok(self.get(c)?)
    }

    /// Applies an engine setting. Only a genuine engine failure triggers a re-attach: a request
    /// with a bad value is refused up front and never touches the audio device.
    fn apply_thx(&mut self, c: &Control, v: &Json) -> Result<(), String> {
        match self.set_thx(c, v) {
            Err(e) if !is_input_error(&e) => {
                // The audio device may have been re-plugged since we attached: re-attach once and retry.
                self.thx = None;
                self.set_thx(c, v).map_err(|e2| if e2 == e { e } else { format!("{e}; retry: {e2}") })
            }
            other => other,
        }
    }

    /// Resets the equalizer for the control (only where the engine has a reset).
    pub fn reset_eq(&mut self, id: &str) -> Result<String, Fail> {
        let c = CONTROLS.iter().find(|c| c.id == id).ok_or("unknown control")?;
        let Src::Eq { reset: Some(f), .. } = &c.src else { return Err("this equalizer has no reset".into()) };
        self.governor.admit("eq_reset", eq_reset_limits())?;
        let done = self.thx().and_then(|t| t.call_bool(f)).and_then(|ok| if ok { Ok(()) } else { Err("the THX engine rejected the reset".to_string()) });
        self.governor.settled(false, &done);
        done?;
        sleep(Duration::from_millis(120));
        Ok(self.get(c)?)
    }

    pub fn battery_json(&mut self) -> String {
        match Headset::open().and_then(|h| h.battery()) {
            Ok(s) => format!(
                "{{\"connected\":{},\"percent\":{},\"charge\":{},\"millivolts\":{}}}",
                s.connected,
                s.percent.map_or("null".to_string(), |p| p.to_string()),
                json::quote(s.charge.name()),
                s.millivolts
            ),
            Err(e) => format!("{{\"error\":{}}}", json::quote(&e)),
        }
    }

    /// Descriptions of every control (and the choice lists) for building a UI.
    pub fn controls_json(&mut self) -> String {
        let mut items = Vec::new();
        for c in CONTROLS {
            let mut s = format!("{{\"id\":{},\"group\":{},\"label\":{}", json::quote(c.id), json::quote(c.group), json::quote(c.label));
            match &c.kind {
                Kind::Toggle => s.push_str(",\"kind\":\"toggle\""),
                Kind::Slider { min, max, step } => s.push_str(&format!(",\"kind\":\"slider\",\"min\":{},\"max\":{},\"step\":{}", json::num(*min), json::num(*max), json::num(*step))),
                Kind::Eq => s.push_str(",\"kind\":\"eq\",\"min\":-12,\"max\":12"),
                Kind::Choice => {
                    s.push_str(",\"kind\":\"choice\",\"choices\":[");
                    if let Src::Name { list, list_key, .. } = &c.src {
                        let names = self.thx().and_then(|t| t.call_string(list)).and_then(|t| Json::parse(&t));
                        if let Ok(j) = names {
                            let quoted: Vec<String> = j.get(list_key).and_then(Json::as_array).unwrap_or(&[]).iter().filter_map(Json::as_str).map(json::quote).collect();
                            s.push_str(&quoted.join(","));
                        }
                    }
                    s.push(']');
                }
            }
            if matches!(c.src, Src::Eq { reset: Some(_), .. }) {
                s.push_str(",\"resettable\":true");
            }
            let l = limits(c);
            s.push_str(&format!(",\"settle_ms\":{}", l.settle.as_millis()));
            if l.heavy() {
                s.push_str(",\"heavy\":true");
            }
            s.push('}');
            items.push(s);
        }
        format!("[{}]", items.join(","))
    }

    /// Battery plus the current value (or error) of every control.
    pub fn state_json(&mut self) -> String {
        let mut values = Vec::new();
        let mut errors = Vec::new();
        // Attach to the THX engine once; if that fails, every THX control reports the same reason.
        let thx_ready = self.thx().map(|_| ());
        // Ask the headset once. When it is off, each read waits over a second for a reply that
        // never comes, so a second read would only repeat the wait.
        let battery = self.battery_json();
        // The two auto-off controls share one register: read it once for both.
        let sleep_reg = if battery.contains(headset::NO_REPLY) { Err(headset::NO_REPLY.to_string()) } else { Headset::open().and_then(|h| h.sleep()) };
        for c in CONTROLS {
            let result = match (&c.src, &thx_ready) {
                (Src::SleepOn, _) => sleep_reg.clone().map(|s| s.0.to_string()),
                (Src::SleepMinutes, _) => sleep_reg.clone().map(|s| s.1.to_string()),
                (_, Err(e)) if !Self::is_hid(c) => Err(e.clone()),
                _ => self.get(c),
            };
            match result {
                Ok(v) => values.push(format!("{}:{v}", json::quote(c.id))),
                Err(e) => errors.push(format!("{}:{}", json::quote(c.id), json::quote(&e))),
            }
        }
        // The version is how the web app tells an old Canal from a current one. 0.9.0 sends none.
        let version = json::quote(env!("CARGO_PKG_VERSION"));
        format!("{{\"version\":{version},\"battery\":{battery},\"values\":{{{}}},\"errors\":{{{}}}}}", values.join(","), errors.join(","))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    const IDS: [&str; 14] = ["c0", "c1", "c2", "c3", "c4", "c5", "c6", "c7", "c8", "c9", "c10", "c11", "c12", "c13"];

    fn lim(settle_ms: u64, discrete: bool, hid: bool) -> Limits {
        Limits { settle: Duration::from_millis(settle_ms), discrete, hid }
    }

    /// Pretends `by` has passed since everything the governor has recorded so far.
    fn age(g: &mut Governor, by: Duration) {
        g.cooled -= by;
        g.last_heavy = g.last_heavy.map(|t| t - by);
        g.held_until = g.held_until.map(|t| t - by);
        for t in g.recent.iter_mut().chain(g.switches.iter_mut()) {
            *t -= by;
        }
        for (_, t) in g.last.iter_mut() {
            *t -= by;
        }
    }

    #[test]
    fn caps_changes_per_second() {
        let mut g = Governor::new();
        for &id in &IDS[..tuning::get().changes_per_second()] {
            assert!(g.admit(id, lim(0, false, false)).is_ok());
        }
        let refused = g.admit(IDS[12], lim(0, false, false)).unwrap_err();
        assert!(refused.message.contains("per second"));
        assert!(matches!(refused.retry_after_ms, Some(1..=1001)), "{:?}", refused.retry_after_ms);
        age(&mut g, Duration::from_millis(1100));
        assert!(g.admit(IDS[12], lim(0, false, false)).is_ok(), "accepted again once the second is over");
    }

    #[test]
    fn a_control_is_left_alone_while_it_applies_its_change() {
        let mut g = Governor::new();
        assert!(g.admit("spatial", lim(800, true, false)).is_ok());
        let refused = g.admit("spatial", lim(800, true, false)).unwrap_err();
        assert!(refused.message.contains("still applying"));
        assert!(matches!(refused.retry_after_ms, Some(1..=801)), "{:?}", refused.retry_after_ms);
        assert!(g.admit("bass_boost", lim(500, true, false)).is_ok(), "other controls are unaffected");
        age(&mut g, Duration::from_millis(801));
        assert!(g.admit("spatial", lim(800, true, false)).is_ok(), "accepted again after its grace time");
    }

    #[test]
    fn waiting_exactly_as_long_as_told_is_enough() {
        let mut g = Governor::new();
        assert!(g.admit("volume", lim(80, false, false)).is_ok());
        let wait_ms = g.admit("volume", lim(80, false, false)).unwrap_err().retry_after_ms.unwrap();
        assert!(wait_ms <= 81);
        thread::sleep(Duration::from_millis(wait_ms));
        assert!(g.admit("volume", lim(80, false, false)).is_ok());
    }

    #[test]
    fn a_refused_request_costs_nothing() {
        let mut g = Governor::new();
        assert!(g.admit("spatial", lim(800, true, false)).is_ok());
        for _ in 0..200 {
            assert!(g.admit("spatial", lim(800, true, false)).is_err());
        }
        assert_eq!(g.switches.len(), 1, "refusals must not use up the switch budget");
        assert_eq!(g.recent.len(), 1, "refusals must not count as changes");
        age(&mut g, Duration::from_millis(801));
        assert!(g.admit("spatial", lim(800, true, false)).is_ok(), "hammering must not have extended the wait");
    }

    #[test]
    fn switches_and_presets_share_a_budget_but_sliders_do_not() {
        let mut g = Governor::new();
        for &id in &IDS[..tuning::get().switches_per_window()] {
            assert!(g.admit(id, lim(0, true, false)).is_ok());
            g.heat = 0.0; // the budget on its own: the ladder has its own tests
        }
        age(&mut g, Duration::from_millis(1100)); // past the per-second cap, inside the switch window
        let refused = g.admit(IDS[12], lim(0, true, false)).unwrap_err();
        assert!(refused.message.contains("switches"), "{}", refused.message);
        assert!(matches!(refused.retry_after_ms, Some(1..=5001)), "{:?}", refused.retry_after_ms);
        assert!(g.admit("volume", lim(0, false, false)).is_ok(), "a slider is not a switch");
        age(&mut g, Duration::from_secs(6));
        assert!(g.admit(IDS[12], lim(0, true, false)).is_ok(), "the budget refills");
    }

    #[test]
    fn headset_settings_wait_a_second_between_changes() {
        let mut g = Governor::new();
        assert!(g.admit("sidetone", lim(1000, false, true)).is_ok());
        assert!(g.admit("sidetone", lim(1000, false, true)).is_err());
        assert!(g.admit("auto_off", lim(1000, false, true)).is_ok(), "other settings are unaffected");
    }

    #[test]
    fn engine_rests_after_repeated_failures_but_not_after_bad_input() {
        let mut g = Governor::new();
        for _ in 0..10 {
            g.settled(false, &Err("value must be between 0 and 100".into()));
        }
        assert!(g.admit("volume", lim(0, false, false)).is_ok(), "bad input must not trip the cool-down");
        for _ in 0..tuning::get().failures_before_rest() {
            g.settled(false, &Err("DeviceInitialize failed".into()));
        }
        let resting = g.admit("volume", lim(0, false, false)).unwrap_err();
        assert!(resting.message.contains("resting"));
        assert!(resting.retry_after_ms.is_some());
        assert!(g.admit("sidetone", lim(1000, false, true)).is_ok(), "headset hardware is independent of the engine");
        g.cooldown_until = Some(Instant::now() - Duration::from_secs(1));
        assert!(g.admit("volume", lim(0, false, false)).is_ok(), "the engine is usable again after the rest period");
    }

    #[test]
    fn every_control_has_a_sensible_grace_time() {
        for c in CONTROLS {
            let l = limits(c);
            let ms = l.settle.as_millis();
            assert!((80..=1000).contains(&ms), "{}: {ms} ms", c.id);
            assert_eq!(l.hid, App::is_hid(c), "{}", c.id);
            match c.kind {
                Kind::Slider { .. } if !l.hid => assert_eq!(ms, 80, "{}: audio sliders must stay draggable", c.id),
                Kind::Choice => assert_eq!(ms, 1000, "{}: presets reload the effect chain", c.id),
                Kind::Toggle if !l.hid && c.id != "spatial" => assert_eq!(ms, 500, "{}", c.id),
                _ => {}
            }
            assert_eq!(l.discrete, !l.hid && matches!(c.kind, Kind::Toggle | Kind::Choice), "{}", c.id);
            if l.hid {
                assert_eq!(ms, 1000, "{}: headset memory is written at most once a second", c.id);
            }
        }
        assert_eq!(limits(CONTROLS.iter().find(|c| c.id == "spatial").unwrap()).settle, Duration::from_millis(800));
    }

    #[test]
    fn a_slider_dragged_at_its_pace_is_never_refused() {
        // 12 changes a second is the overall cap; the volume slider's own grace (80 ms) allows
        // about 12 a second, so a client that sends every 100 ms must always get through.
        let mut g = Governor::new();
        for _ in 0..30 {
            assert!(g.admit("volume", lim(80, false, false)).is_ok());
            age(&mut g, Duration::from_millis(100));
        }
    }

    #[test]
    fn a_blank_room_is_detected_and_nothing_else_is() {
        assert!(room_is_blank("{\"name\":\"\",\"result\":true}"));
        assert!(!room_is_blank("{\"name\":\"DryStudio\",\"result\":true}"));
        assert!(!room_is_blank("{\"name\":\"Game Default\",\"result\":true}"));
        // Unreadable or unexpected replies are left alone.
        assert!(!room_is_blank(""));
        assert!(!room_is_blank("not json"));
        assert!(!room_is_blank("{\"result\":true}"));
        assert!(!room_is_blank("{\"name\":5}"));
    }

    #[test]
    fn the_fallback_room_is_only_used_when_the_engine_lists_it() {
        assert!(fallback_is_listed("{\"result\":true,\"rooms\":[\"Cafe\",\"DryStudio\",\"Hall\"]}"));
        assert!(!fallback_is_listed("{\"result\":true,\"rooms\":[\"Cafe\",\"Hall\"]}"));
        assert!(!fallback_is_listed("{\"result\":true,\"rooms\":[]}"));
        assert!(!fallback_is_listed("{\"result\":true}"));
        assert!(!fallback_is_listed("garbage"));
    }

    #[test]
    fn input_errors_are_recognised() {
        for e in ["expected a number", "expected true or false", "value must be between 1 and 2", "invalid name", "not one of the available choices"] {
            assert!(is_input_error(e), "{e}");
        }
        assert!(!is_input_error("DeviceInitialize failed"));
    }

    #[test]
    fn every_control_message_used_for_bad_input_is_recognised() {
        // Guards against rewording a validation message without updating is_input_error.
        let (number, name) = (number_in(&Json::Num(500.0), 0.0, 100.0), plain_name("bad/name"));
        assert!(is_input_error(&number.unwrap_err()));
        assert!(is_input_error(&name.unwrap_err()));
    }

    // ---- simulated people ---------------------------------------------------------------------
    // Time is made up here, so minutes of use run in an instant.

    const SWITCHES: [&str; 12] = ["s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11"];
    const SPATIAL: (u64, bool, bool) = (800, true, false);
    const SWITCH: (u64, bool, bool) = (500, true, false);
    const PRESET: (u64, bool, bool) = (1000, true, false);
    const HEADSET: (u64, bool, bool) = (1000, false, true);
    const SLIDER: (u64, bool, bool) = (80, false, false);

    struct Person {
        g: Governor,
        start: Instant,
        at: Duration,
        highest: u8,
        /// Everything they were made to wait, on top of their own pauses.
        waited: Duration,
    }

    impl Person {
        fn new() -> Person {
            Person { g: Governor::new(), start: Instant::now(), at: Duration::ZERO, highest: 0, waited: Duration::ZERO }
        }

        fn now(&self) -> Instant {
            self.start + self.at
        }

        /// Pauses, then presses. The app keeps a control locked until it may be pressed again, so
        /// an early press lands the moment it is allowed.
        fn press(&mut self, pause_ms: u64, id: &'static str, (settle, discrete, hid): (u64, bool, bool)) -> u8 {
            self.at += Duration::from_millis(pause_ms);
            while let Err(refused) = self.g.admit_at(id, lim(settle, discrete, hid), self.now()) {
                let wait = Duration::from_millis(refused.retry_after_ms.expect("a throttle says how long"));
                self.at += wait;
                self.waited += wait;
            }
            let level = self.g.pace_at(self.now()).level;
            self.highest = self.highest.max(level);
            level
        }

        fn never_slowed(&self, who: &str) {
            assert_eq!(self.highest, 0, "{who} reached level {}", self.highest);
            assert_eq!(self.waited, Duration::ZERO, "{who} was made to wait");
        }
    }

    #[test]
    fn someone_looking_around_is_never_slowed() {
        let mut p = Person::new();
        for round in 0..5 {
            for i in 0..10 {
                p.press(900, SWITCHES[(round + i) % 8], SWITCH);
            }
            for _ in 0..4 {
                p.press(2000, "preset", PRESET);
            }
            p.press(1500, "spatial", SPATIAL);
            p.press(3000, "sidetone", HEADSET);
            p.press(1200, "auto_off", HEADSET);
        }
        p.never_slowed("an explorer");
    }

    #[test]
    fn someone_comparing_a_sound_on_and_off_is_never_slowed() {
        let mut p = Person::new();
        for _ in 0..120 {
            p.press(1500, "spatial", SPATIAL);
        }
        p.never_slowed("three minutes of A/B listening");
    }

    #[test]
    fn someone_trying_one_preset_after_another_is_never_slowed() {
        let mut p = Person::new();
        for _ in 0..60 {
            p.press(2000, "preset", PRESET);
        }
        p.never_slowed("two minutes of listening to presets");
    }

    #[test]
    fn a_quick_run_down_every_switch_is_never_slowed() {
        let mut p = Person::new();
        for &id in &SWITCHES {
            p.press(400, id, SWITCH);
        }
        p.never_slowed("twelve switches in five seconds");
    }

    #[test]
    fn someone_fidgeting_in_short_bursts_is_never_slowed() {
        let mut p = Person::new();
        for _ in 0..20 {
            for _ in 0..5 {
                p.press(500, "s0", SWITCH);
            }
            p.at += Duration::from_secs(4);
        }
        p.never_slowed("bursts of five clicks");
    }

    #[test]
    fn working_the_sliders_is_never_slowed() {
        let mut p = Person::new();
        for _ in 0..300 {
            p.press(100, "volume", SLIDER);
        }
        p.press(100, "s0", SWITCH);
        p.never_slowed("half a minute of non-stop dragging");
    }

    #[test]
    fn thousands_of_ordinary_sessions_are_never_slowed() {
        // A small fixed generator, so a failure can be repeated.
        let mut seed = 0x2545_F491_4F6C_DD1Du64;
        let mut roll = move |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % below
        };
        for session in 0..2000 {
            let mut p = Person::new();
            for _ in 0..150 {
                // Mostly a press every half second to eight seconds, now and then a flurry.
                let flurry = if roll(100) < 4 { 2 + roll(5) } else { 1 };
                let mut pause = 500 + roll(7500);
                let what = roll(20);
                for _ in 0..flurry {
                    match what {
                        0..=13 => p.press(pause, SWITCHES[roll(10) as usize], SWITCH),
                        14..=15 => p.press(pause.max(800), "spatial", SPATIAL),
                        16..=17 => p.press(pause.max(1000), "preset", PRESET),
                        18 => p.press(pause.max(1000), "sidetone", HEADSET),
                        _ => p.press(pause, "volume", SLIDER),
                    };
                    pause = 500;
                }
            }
            assert_eq!(p.highest, 0, "session {session} reached level {}", p.highest);
        }
    }

    /// Presses as fast as the app lets them until everything is held, and says when each level came.
    fn hammer(p: &mut Person, targets: &[&'static str], kind: (u64, bool, bool)) -> [Duration; 3] {
        let mut reached = [None; 3];
        for i in 0..1000 {
            // Five clicks a second is someone mashing as hard as a hand can keep up.
            let level = p.press(200, targets[i % targets.len()], kind) as usize;
            for rung in reached.iter_mut().take(level) {
                rung.get_or_insert(p.at);
            }
            if level == 3 {
                return reached.map(|at| at.expect("passed on the way up"));
            }
        }
        panic!("never held after {:?}", p.at);
    }

    #[test]
    fn someone_hammering_is_slowed_and_then_held() {
        let cases: [(&str, &[&'static str], (u64, bool, bool)); 4] = [
            ("one switch", &["s0"], SWITCH),
            ("every switch", &SWITCHES, SWITCH),
            ("the preset list", &["preset"], PRESET),
            ("the headset's memory", &["sidetone", "auto_off", "auto_off_minutes"], HEADSET),
        ];
        for (name, targets, kind) in cases {
            let [slowed, slower, held] = hammer(&mut Person::new(), targets, kind);
            println!("{name}: slowed after {slowed:.1?}, slower after {slower:.1?}, held after {held:.1?}");
            assert!(slowed >= Duration::from_secs(2), "{name}: slowed too eagerly, after {slowed:?}");
            assert!(slowed <= Duration::from_secs(30), "{name}: not slowed until {slowed:?}");
            assert!(slower > slowed && held > slower, "{name}: the ladder must be climbed in order");
            assert!(held >= Duration::from_secs(8), "{name}: held after only {held:?}");
            assert!(held <= Duration::from_secs(50), "{name}: not held until {held:?}");
        }
    }

    #[test]
    fn unhurried_use_is_never_slowed_however_long_it_goes_on() {
        for (who, pause, id, kind) in [("a switch every 1.2 s", 1200, "s0", SWITCH), ("a preset every 1.5 s", 1500, "preset", PRESET), ("a headset setting every 2 s", 2000, "sidetone", HEADSET)] {
            let mut p = Person::new();
            for _ in 0..600 {
                p.press(pause, id, kind);
            }
            p.never_slowed(who);
        }
    }

    #[test]
    fn someone_slowed_who_then_takes_it_easy_is_let_off() {
        for (id, kind) in [("s0", SWITCH), ("preset", PRESET), ("sidetone", HEADSET)] {
            let mut p = Person::new();
            while p.press(150, id, kind) == 0 {}
            for n in 0..60 {
                let level = p.press(2500, id, kind);
                assert!(level <= 1, "{id}: still climbing at an easy pace, level {level} after {n}");
            }
            assert_eq!(p.g.pace_at(p.now()).level, 0, "{id}: never let off");
        }
    }

    #[test]
    fn while_slowed_moving_to_another_control_does_not_help() {
        let mut p = Person::new();
        while p.press(80, "s0", SWITCH) == 0 {}
        let refused = p.g.admit_at("s1", lim(500, true, false), p.now()).unwrap_err();
        assert!((500..=1201).contains(&refused.retry_after_ms.unwrap()), "{:?}", refused.retry_after_ms);
        assert!(p.g.admit_at("volume", lim(80, false, false), p.now()).is_ok(), "sliders stay free until held");
    }

    #[test]
    fn a_hold_refuses_everything_cannot_be_stretched_and_ends_gently() {
        let mut p = Person::new();
        hammer(&mut p, &["s0"], SWITCH);
        let hold = p.g.pace_at(p.now()).hold;
        assert_eq!(hold, Duration::from_secs(8));
        for i in 0..200 {
            let now = p.now() + Duration::from_millis(i * 35);
            for (id, l) in [("s1", lim(500, true, false)), ("volume", lim(80, false, false)), ("sidetone", lim(1000, false, true))] {
                assert!(p.g.admit_at(id, l, now).is_err(), "{id} got through a hold");
            }
        }
        p.at += hold + Duration::from_millis(1);
        assert!(p.g.admit_at("s1", lim(500, true, false), p.now()).is_ok(), "hammering must not stretch the hold");
        assert_eq!(p.g.pace_at(p.now()).level, 1, "still watchful straight afterwards");
        p.at += Duration::from_secs(20);
        assert_eq!(p.g.pace_at(p.now()).level, 0, "forgotten after a quiet spell");
    }

    #[test]
    fn carrying_on_after_a_hold_brings_the_next_one_sooner() {
        let mut p = Person::new();
        let [.., first] = hammer(&mut p, &["s0"], SWITCH);
        p.at += Duration::from_secs(8);
        let before = p.at;
        let [.., again] = hammer(&mut p, &["s0"], SWITCH);
        assert!(again - before < first, "{:?} against {first:?}", again - before);
    }
}
