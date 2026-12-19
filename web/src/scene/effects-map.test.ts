import { describe, expect, it } from "vitest";
import { activeEffects } from "./effects-map";

describe("effects around the model", () => {
  it("shows one for each feature that is switched on", () => {
    expect(activeEffects({ spatial: true, bass_boost: false, noise_cancel: true })).toEqual(["spatial", "noise"]);
  });

  it("shows none for anything else", () => {
    expect(activeEffects({ volume: 80, mute: true, spatial: undefined, preset: "Flat" })).toEqual([]);
  });
});
