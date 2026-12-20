/**
 * A pretend Canal for working on the look of the app (`pnpm run dev`, then add `?demo`). Nothing
 * here reaches a headset, and it is left out of the built site. The control list mirrors
 * bridge/src/controls.rs; the preset names are made up.
 */

import type { ApplyOutcome, Control, Outcome, State, Value } from "../lib/canal";
import { LATEST } from "../lib/version";

const SOUND = "Sound";
const MIC = "Microphone";
const HEADSET = "Headset";

const toggle = (id: string, group: string, label: string, settle_ms = 500): Control => ({ id, group, label, kind: "toggle", settle_ms });
const level = (id: string, group: string, label: string, min = 0, max = 100): Control => ({ id, group, label, kind: "slider", min, max, step: 1, settle_ms: 80 });
const eq = (id: string, group: string, label: string, resettable = false): Control => ({ id, group, label, kind: "eq", min: -12, max: 12, settle_ms: 150, ...(resettable && { resettable }) });
const choice = (id: string, group: string, label: string, choices: string[]): Control => ({ id, group, label, kind: "choice", choices, settle_ms: 1000 });

const WORDS = ["Flat", "Music", "Movie", "Game", "Voice", "Night", "Podcast", "Bass"];
const PRESETS = WORDS.flatMap((word) => [word, `${word} Warm`, `${word} Bright`, `${word} Wide`]);

const CONTROLS: Control[] = [
  toggle("spatial", SOUND, "THX Spatial Audio", 800),
  level("volume", SOUND, "Headset volume"),
  toggle("mute", SOUND, "Mute headset"),
  toggle("bass_boost", SOUND, "Bass Boost"),
  level("bass_boost_level", SOUND, "Bass Boost level"),
  toggle("normalization", SOUND, "Sound Normalization"),
  level("normalization_level", SOUND, "Sound Normalization level"),
  toggle("voice_clarity", SOUND, "Voice Clarity"),
  level("voice_clarity_level", SOUND, "Voice Clarity level"),
  choice("preset", SOUND, "Sound preset", PRESETS),
  eq("eq", SOUND, "Equalizer", true),
  level("mic_volume", MIC, "Mic volume"),
  toggle("mic_mute", MIC, "Mute mic"),
  toggle("vocal_clarity", MIC, "Vocal Clarity"),
  level("vocal_clarity_level", MIC, "Vocal Clarity level"),
  toggle("noise_cancel", MIC, "Noise Cancellation"),
  level("noise_cancel_level", MIC, "Noise Cancellation level"),
  toggle("voice_gate", MIC, "Voice Gate"),
  level("voice_gate_level", MIC, "Voice Gate threshold (dB)", -80, -10),
  toggle("mic_normalization", MIC, "Volume Normalization"),
  level("mic_normalization_level", MIC, "Volume Normalization level"),
  toggle("mic_eq", MIC, "Mic Equalizer"),
  choice("mic_preset", MIC, "Mic EQ preset", ["Flat", "Broadcast", "Conference", "Custom"]),
  eq("mic_eq_gains", MIC, "Mic Equalizer bands"),
  level("sidetone", HEADSET, "Sidetone (hear your own voice)"),
  toggle("auto_off", HEADSET, "Auto power-off"),
  level("auto_off_minutes", HEADSET, "Auto power-off after (min)", 15, 60),
];

const values: Record<string, Value> = {
  spatial: true,
  volume: 62,
  mute: false,
  bass_boost: true,
  bass_boost_level: 40,
  normalization: false,
  normalization_level: 50,
  voice_clarity: false,
  voice_clarity_level: 30,
  preset: "Music Warm",
  eq: [4, 3, 1.5, 0, -1, -1, 0.5, 2, 3, 3.5],
  mic_volume: 80,
  mic_mute: false,
  vocal_clarity: true,
  vocal_clarity_level: 55,
  noise_cancel: true,
  noise_cancel_level: 70,
  voice_gate: false,
  voice_gate_level: -40,
  mic_normalization: false,
  mic_normalization_level: 40,
  mic_eq: true,
  mic_preset: "Broadcast",
  mic_eq_gains: [-3, -2, 0, 1, 2, 3, 2, 1, 0, -1],
  sidetone: 20,
  auto_off: true,
  auto_off_minutes: 30,
};

/** A rough copy of Canal's ladder (bridge/src/controls.rs), only to show how it looks. */
function ladder() {
  const GAPS = [0, 1200, 2000];
  const rung = (heat: number) => (heat >= 18 ? 2 : heat >= 12 ? 1 : 0);
  let heat = 0;
  let then = 0;
  let last = -Infinity;
  let step = 0;
  let heldUntil = 0;
  // `takes` is how long the change runs for; the next wait counts from its end.
  return (heavy: boolean, weight = heavy ? 1 : 0.1, takes = 0) => {
    const now = performance.now();
    const gap = GAPS[step]!;
    if (now < heldUntil || (heavy && now - last < gap)) {
      const wait = Math.ceil(now < heldUntil ? heldUntil - now : gap - (now - last));
      return { refused: wait, pace: { level: now < heldUntil ? 3 : step, hold_ms: wait } };
    }
    heat = Math.max(0, heat - Math.max(0, now - then) / 1000);
    then = now;
    const pushing = heavy && step > 0 && now - last < gap + 600;
    heat += pushing ? weight * (1 + step) + gap / 1000 : weight;
    if (heat >= 28) {
      heldUntil = then = now + takes + 8000;
      heat = 12;
      step = 0;
      return { pace: { level: 3, hold_ms: 8000 } };
    }
    if (heavy) {
      last = now + takes;
      step = rung(heat);
    }
    return { pace: heavy && step ? { level: step, hold_ms: GAPS[step]! } : undefined };
  };
}

const later = <T>(result: T, ms: number) => new Promise<T>((resolve) => setTimeout(() => resolve(result), ms));

const flag = (name: string) => new URLSearchParams(location.search).has(name);

const inProfile = (control: Control) => control.group !== HEADSET && !["volume", "mute", "mic_mute"].includes(control.id);

/** `?demo&off` shows the app with the pretend headset switched off, `?demo&old` with an old Canal. */
export function demoSession() {
  const pace = ladder();
  const kindOf = (id: string) => CONTROLS.find((control) => control.id === id)?.kind;
  const heavy = (id: string) => kindOf(id) === "toggle" || kindOf(id) === "choice" || id === "sidetone" || id.startsWith("auto_off");
  const paced = (id: string, value: Value, ms: number, apply: () => void) => {
    const { refused, pace: told } = pace(heavy(id));
    if (refused !== undefined) return later<Outcome>({ ok: false, error: "slowed", retry_after_ms: refused, pace: told }, 20);
    apply();
    return later<Outcome>({ ok: true, value, pace: told }, ms);
  };
  // Read each time, so the address can be changed to switch it off and on while the app is open.
  const battery = () => {
    const on = !flag("off");
    return { connected: on, percent: on ? 78 : null, charge: "discharging", millivolts: on ? 3900 : 0 };
  };
  return {
    battery: () => later(battery(), 200),
    // Canal 0.9.0 (`?demo&old`) marks nothing as part of a profile.
    controls: () => later(CONTROLS.map((control) => ({ ...control, ...(heavy(control.id) && { heavy: true }), ...(!flag("old") && inProfile(control) && { profile: true }) })), 60),
    apply: (wanted: Record<string, Value>) => {
      const changed = Object.keys(wanted).filter((id) => JSON.stringify(values[id]) !== JSON.stringify(wanted[id]));
      // About as long as Canal takes: presets settle for a second each, Spatial Audio a little less.
      // `?demo&slow` drags it out, to see a delay.
      const presets = changed.filter((id) => kindOf(id) === "choice").length;
      const settling = presets + (changed.includes("spatial") ? 1 : 0);
      const ms = flag("slow") ? 8000 : 40 + changed.length * 120 + settling * 880;
      // Weighed as Canal weighs it: by what it moves.
      const weight = changed.length ? 1.5 + presets * 1.5 + (settling - presets) + (changed.length - settling) * 0.1 : 0;
      const { refused, pace: told } = weight ? pace(true, weight, ms) : { refused: undefined, pace: undefined };
      if (refused !== undefined) return later<ApplyOutcome>({ ok: false, error: "slowed", retry_after_ms: refused, pace: told }, 20);
      Object.assign(values, wanted);
      return later<ApplyOutcome>({ ok: true, value: { changed, values: { ...wanted }, errors: {} }, pace: told }, ms);
    },
    // Canal 0.9.0 says neither its Razer library's version nor Windows'. `?demo&fault` has one
    // setting that cannot be read, to see what the bug details say then.
    state: () =>
      later<State>(
        {
          version: flag("old") ? "0.8.0" : LATEST,
          ...(!flag("old") && { razer: "1.1.42.1", windows: "10.0.26300" }),
          battery: battery(),
          values: { ...values },
          errors: flag("fault") ? { volume: String.raw`could not load C:\Users\jane\AppData\Local\Razer\thx.dll (Win32 error 126) token 0123456789abcdef0123456789abcdef` } : {},
        },
        700,
      ),
    set: (id: string, value: Value) => paced(id, value, 120, () => void (values[id] = value)),
    resetEq: (id: string) => {
      const flat = Array<number>(10).fill(0);
      return paced(id, flat, 200, () => void (values[id] = flat));
    },
    unpair: () => later(undefined, 50),
    stop: () => later(undefined, 200),
  };
}
