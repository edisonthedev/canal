//! The table of everything the headset can be asked to do, and the glue that reads and writes
//! each item through the right channel (HID for headset hardware, the THX DLL for audio effects).
//!
//! `App` owns all device state and is only ever used from the one worker thread (COM and the THX
//! DLL are initialised on that thread). Nothing is polled in the background: every call is the
//! direct result of a request.

use crate::headset::Headset;
use crate::json::{self, Json};
use crate::thx::Thx;
use std::{thread::sleep, time::Duration};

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

/// Preset / room names are passed to the DLL as text, so only plain names are accepted.
fn plain_name(s: &str) -> Result<&str, String> {
    let ok = !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-' | '&' | '.'));
    if ok { Ok(s) } else { Err("invalid name".into()) }
}

impl App {
    pub fn new() -> App {
        App { thx: None, sidetone: None }
    }

    /// THX is loaded on first use, so a bridge that is never asked for effects never loads it.
    fn thx(&mut self) -> Result<&Thx, String> {
        if self.thx.is_none() {
            self.thx = Some(Thx::open()?);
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

    /// Applies a value, then returns the value read back (what the headset really holds now).
    pub fn set(&mut self, id: &str, v: &Json) -> Result<String, String> {
        let c = CONTROLS.iter().find(|c| c.id == id).ok_or("unknown control")?;
        if Self::is_hid(c) {
            self.set_hid(c, v)?;
        } else if let Err(e) = self.set_thx(c, v) {
            // The audio device may have been re-plugged since we attached: re-attach once and retry.
            self.thx = None;
            self.set_thx(c, v).map_err(|e2| if e2 == e { e } else { format!("{e}; retry: {e2}") })?;
        }
        sleep(Duration::from_millis(120));
        self.get(c)
    }

    /// Resets the equalizer for the control (only where the engine has a reset).
    pub fn reset_eq(&mut self, id: &str) -> Result<String, String> {
        let c = CONTROLS.iter().find(|c| c.id == id).ok_or("unknown control")?;
        let Src::Eq { reset: Some(f), .. } = &c.src else { return Err("this equalizer has no reset".into()) };
        if !self.thx()?.call_bool(f)? {
            return Err("the THX engine rejected the reset".into());
        }
        sleep(Duration::from_millis(120));
        self.get(c)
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
        // The two auto-off controls share one register: read it once for both.
        let sleep_reg = Headset::open().and_then(|h| h.sleep());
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
        format!("{{\"battery\":{},\"values\":{{{}}},\"errors\":{{{}}}}}", self.battery_json(), values.join(","), errors.join(","))
    }
}
