//! canalctl: command-line helper for the headset. Handy for scripting and for checking a feature
//! without the server. The always-running piece is `canal`; this tool is only used on demand.
#![allow(dead_code)]

#[path = "../gate.rs"]
mod gate;
#[path = "../headset.rs"]
mod headset;
#[path = "../json.rs"]
mod json;
#[path = "../thx.rs"]
mod thx;

use headset::Headset;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match a.as_slice() {
        ["battery"] => cmd_battery(false),
        ["battery", "--json"] => cmd_battery(true),
        ["sleep"] => cmd_sleep(None),
        ["sleep", v] => cmd_sleep(Some(v)),
        ["sidetone", v] => cmd_sidetone(v),
        ["probe", rest @ ..] if !rest.is_empty() => cmd_probe(rest),
        ["thx", "dump"] => cmd_thx_dump(),
        // Developer tool: send a text value (e.g. an EQ payload) and show the matching getter.
        ["thx", "set-str", func, text] => cmd_thx_set_str(func, text),
        ["thx", "set", func, value] => cmd_thx_set(func, value, 1500, "none"),
        ["thx", "set", func, value, gap] => {
            gap.parse::<u64>().map_err(|_| "gap must be milliseconds".to_string()).and_then(|g| cmd_thx_set(func, value, g, "none"))
        }
        // pre = none | nostr (read every non-text getter first) | all (read everything first)
        ["thx", "set", func, value, gap, "thread"] => {
            // Same call, but from a spawned worker thread, the way the server does it.
            let (func, value) = (func.to_string(), value.to_string());
            match gap.parse::<u64>() {
                Ok(g) => std::thread::spawn(move || cmd_thx_set(&func, &value, g, "none")).join().unwrap_or_else(|_| Err("worker thread panicked".into())),
                Err(_) => Err("gap must be milliseconds".to_string()),
            }
        }
        ["thx", "set", func, value, gap, pre] => {
            gap.parse::<u64>().map_err(|_| "gap must be milliseconds".to_string()).and_then(|g| cmd_thx_set(func, value, g, pre))
        }
        _ => {
            eprintln!(
                "canalctl 0.2  (command-line helper; the quiet background piece is canal)\n\nUSAGE:\n  canalctl battery [--json]      battery / charge state\n  canalctl sleep [off|15-60]     show / set auto power-off (minutes)\n  canalctl sidetone <0-100|off>  mic monitoring level\n  canalctl thx dump              read every THX setting (read-only)\n  canalctl probe <fd ...>        developer tool: send one read command, print raw replies"
            );
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn cmd_battery(as_json: bool) -> Result<(), String> {
    let s = Headset::open()?.battery()?;
    if as_json {
        println!(
            "{{\"connected\":{},\"percent\":{},\"charge\":\"{}\",\"millivolts\":{}}}",
            s.connected,
            s.percent.map_or("null".to_string(), |p| p.to_string()),
            s.charge.name(),
            s.millivolts
        );
    } else if !s.connected {
        println!("Receiver found, headset is off or asleep.");
    } else {
        let pct = s.percent.map_or("--".to_string(), |p| format!("{p}%"));
        println!("Battery {pct}  ({}, {} mV)", s.charge.name(), s.millivolts);
    }
    Ok(())
}

fn cmd_sleep(arg: Option<&str>) -> Result<(), String> {
    let hs = Headset::open()?;
    let (en, min) = hs.sleep()?;
    println!("auto power-off now: {} ({min} min)", if en { "on" } else { "off" });
    let Some(arg) = arg else { return Ok(()) };
    let (new_en, new_min) = match arg {
        "off" => (false, None),
        m => (true, Some(m.parse::<u16>().map_err(|_| "use: sleep [off|15-60]".to_string())?)),
    };
    let (en2, min2) = hs.set_sleep(new_en, new_min)?;
    println!("auto power-off after write: {} ({min2} min)", if en2 { "on" } else { "off" });
    Ok(())
}

fn cmd_sidetone(arg: &str) -> Result<(), String> {
    let level: u8 = if arg == "off" { 0 } else { arg.parse().map_err(|_| "use: sidetone <0-100|off>".to_string())? };
    Headset::open()?.set_sidetone(level)?;
    println!("sidetone set to {level}%");
    Ok(())
}

fn cmd_probe(hex: &[&str]) -> Result<(), String> {
    let cmd: Result<Vec<u8>, _> = hex.iter().map(|h| u8::from_str_radix(h, 16)).collect();
    let cmd = cmd.map_err(|_| "probe arguments must be hex bytes".to_string())?;
    for (i, line) in Headset::open()?.probe(&cmd)?.iter().enumerate() {
        println!("{:>4} ms  {line}", (i + 1) * 100);
    }
    Ok(())
}

/// Developer tool: `thx set SetCaptureEQ true|false|<int>` then prints the matching getter at
/// several delays, to see how quickly the engine applies a value.
fn cmd_thx_set(func: &str, values: &str, gap_ms: u64, pre: &str) -> Result<(), String> {
    if !func.starts_with("Set") || !func.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("function must look like SetSomething".into());
    }
    let getter = format!("Get{}", &func[3..]);
    let t = thx::Thx::open()?;
    let show = |t: &thx::Thx| -> String {
        t.call_bool(&getter).map(|v| v.to_string()).or_else(|_| t.call_int(&getter).map(|v| v.to_string())).unwrap_or_else(|e| e)
    };
    match pre {
        "nostr" => read_all(&t, false, false),
        "all" => read_all(&t, false, true),
        _ => {}
    }
    println!("before: {}", show(&t));
    // `values` may be a comma list such as "true,false"; `gap_ms` is the pause between them.
    for (i, value) in values.split(',').enumerate() {
        if i > 0 {
            std::thread::sleep(std::time::Duration::from_millis(gap_ms));
        }
        let accepted = match value {
            "true" => t.set_bool(func, true)?,
            "false" => t.set_bool(func, false)?,
            n => t.set_int(func, n.parse::<i32>().map_err(|_| "value must be true, false or an integer".to_string())?)?,
        };
        println!("{func}({value}) accepted: {accepted}   read-back right after: {}", show(&t));
    }
    let start = std::time::Instant::now();
    for wait in [0u64, 150, 350, 1000, 2000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        println!("{:>5} ms after: {}", start.elapsed().as_millis(), show(&t));
    }
    Ok(())
}

/// Developer tool: `thx set-str SetCaptureEQGains '{"eq":[...]}'`, then the getter's reply.
fn cmd_thx_set_str(func: &str, text: &str) -> Result<(), String> {
    if !func.starts_with("Set") || !func.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("function must look like SetSomething".into());
    }
    let getter = format!("Get{}", &func[3..]);
    let t = thx::Thx::open()?;
    println!("before: {}", t.call_string(&getter).unwrap_or_else(|e| e));
    println!("{func} accepted: {}", t.set_string(func, text)?);
    for wait in [150u64, 500, 1000] {
        std::thread::sleep(std::time::Duration::from_millis(wait));
        println!("{wait:>5} ms later: {}", t.call_string(&getter).unwrap_or_else(|e| e));
    }
    Ok(())
}

/// Read-only: asks the THX engine for every value it can report, so the formats are visible.
fn cmd_thx_dump() -> Result<(), String> {
    let t = thx::Thx::open()?;
    println!("THX DLL {}   container {}", t.dll_version, t.container());
    read_all(&t, true, true);
    Ok(())
}

/// Calls every getter once. `strings` = include the calls that return text (and get freed).
fn read_all(t: &thx::Thx, print: bool, strings: bool) {
    // (kind, function): b = bool, i = int, f = float, s = string
    let items: &[(char, &str)] = &[
        ('b', "GetRenderSpatialProcessing"),
        ('b', "GetRenderListeningMode"),
        ('b', "GetRenderBassBoost"),
        ('i', "GetRenderBassBoostLevel"),
        ('b', "GetRenderNormalization"),
        ('i', "GetRenderNormalizationLevel"),
        ('b', "GetRenderVocalClarity"),
        ('i', "GetRenderVocalClarityLevel"),
        ('b', "GetRenderMute"),
        ('i', "GetRenderVolume"),
        ('i', "GetRenderVolumeDB"),
        ('s', "GetRenderVolumeRange"),
        ('s', "GetRenderPreset"),
        ('s', "GetRenderRoom"),
        ('s', "GetRenderEQGains"),
        ('b', "GetCaptureMuteBySystem"),
        ('i', "GetCaptureVolumeBySystem"),
        ('b', "GetCaptureVocalClarity"),
        ('i', "GetCaptureVocalClarityLevel"),
        ('b', "GetCaptureNoiseReduction"),
        ('i', "GetCaptureNoiseReductionLevel"),
        ('b', "GetCaptureVoiceGate"),
        ('f', "GetCaptureVoiceGateLevel"),
        ('b', "GetCaptureNormalization"),
        ('i', "GetCaptureNormalizationLevel"),
        ('b', "GetCaptureEQ"),
        ('s', "GetCaptureEQGains"),
        ('s', "GetCapturePresetList"),
        ('s', "GetCapturePreset"),
    ];
    for (kind, name) in items {
        if *kind == 's' && !strings {
            continue;
        }
        let shown = match kind {
            'b' => t.call_bool(name).map(|v| v.to_string()),
            'i' => t.call_int(name).map(|v| v.to_string()),
            'f' => t.call_float(name).map(|v| v.to_string()),
            _ => t.call_string(name),
        };
        if print {
            match shown {
                Ok(v) => println!("{name:<34} {v}"),
                Err(e) => println!("{name:<34} ERROR {e}"),
            }
        }
    }
}
