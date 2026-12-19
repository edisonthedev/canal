/** The three places on the headset that can be opened, and the short names the app uses. */

import type { Part } from "../scene/motion";
import type { IconName } from "./Icon.svelte";

export const PARTS: { part: Part; group: string; label: string; icon: IconName }[] = [
  { part: "sound", group: "Sound", label: "Sound", icon: "speaker" },
  { part: "mic", group: "Microphone", label: "Mic", icon: "mic" },
  { part: "headset", group: "Headset", label: "Headset", icon: "power" },
];

const LOOKS: Record<string, { name: string; icon: IconName }> = {
  spatial: { name: "THX Spatial", icon: "spatial" },
  bass_boost: { name: "Bass boost", icon: "bass" },
  normalization: { name: "Normalize", icon: "level" },
  voice_clarity: { name: "Voice clarity", icon: "clarity" },
  vocal_clarity: { name: "Vocal clarity", icon: "clarity" },
  noise_cancel: { name: "Noise cancel", icon: "shield" },
  voice_gate: { name: "Voice gate", icon: "gate" },
  mic_normalization: { name: "Normalize", icon: "level" },
  mic_eq: { name: "Equalizer", icon: "bars" },
  sidetone: { name: "Sidetone", icon: "ear" },
  auto_off: { name: "Auto off", icon: "power" },
};

/** A short name and a picture for a control. One without an entry keeps Canal's own label. */
export function look(id: string, label: string): { name: string; icon?: IconName } {
  return LOOKS[id] ?? { name: label };
}
