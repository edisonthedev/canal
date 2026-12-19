/**
 * A pretend Canal for working on the look of the app (`pnpm run dev`, then add `?demo`). Nothing
 * here reaches a headset, and it is left out of the built site. The control list mirrors
 * bridge/src/controls.rs; the preset names are made up.
 */

import type { Control, Outcome, State, Value } from "../lib/canal";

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

const later = <T>(result: T, ms: number) => new Promise<T>((resolve) => setTimeout(() => resolve(result), ms));

/** `?demo&off` shows the app with the pretend headset switched off. */
export function demoSession() {
  // Read each time, so the address can be changed to switch it off and on while the app is open.
  const battery = () => {
    const on = !new URLSearchParams(location.search).has("off");
    return { connected: on, percent: on ? 78 : null, charge: "discharging", millivolts: on ? 3900 : 0 };
  };
  return {
    battery: () => later(battery(), 200),
    controls: () => later(CONTROLS, 60),
    state: () => later<State>({ battery: battery(), values: { ...values }, errors: {} }, 700),
    set: (id: string, value: Value) => {
      values[id] = value;
      return later<Outcome>({ ok: true, value }, 120);
    },
    resetEq: (id: string) => {
      values[id] = Array<number>(10).fill(0);
      return later<Outcome>({ ok: true, value: values[id] }, 200);
    },
    unpair: () => later(undefined, 50),
  };
}
