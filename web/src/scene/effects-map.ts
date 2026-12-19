/** Which switch shows which effect around the model. Kept free of WebGL so it can be tested. */

export const EFFECT_OF = {
  spatial: "spatial",
  bass_boost: "bass",
  normalization: "level",
  voice_clarity: "clarity",
  vocal_clarity: "voice",
  noise_cancel: "noise",
  voice_gate: "gate",
  mic_normalization: "micLevel",
} as const;

export type Effect = (typeof EFFECT_OF)[keyof typeof EFFECT_OF];

export function activeEffects(values: Record<string, unknown>): Effect[] {
  return Object.entries(EFFECT_OF)
    .filter(([id]) => values[id] === true)
    .map(([, effect]) => effect);
}
