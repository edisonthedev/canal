import { describe, expect, it } from "vitest";
import type { Control } from "./canal";
import { arrange, sectionKey } from "./layout";

const c = (id: string, kind: Control["kind"]): Control => ({ id, kind, group: "g", label: id, settle_ms: 100 });

const ids = (controls: Control[]) =>
  arrange(controls).map((s) => {
    if (s.kind === "level") return [s.kind, s.level.id, s.mute?.id];
    if (s.kind === "feature") return [s.kind, s.toggle.id, s.amount?.id];
    if (s.kind === "equalizer") return [s.kind, s.bands.id, s.toggle?.id, s.preset?.id];
    return [s.kind, s.control.id];
  });

describe("arranging controls", () => {
  it("pairs mute with its volume, levels with their switches and presets with their equalizer", () => {
    const sound = [c("spatial", "toggle"), c("volume", "slider"), c("mute", "toggle"), c("bass_boost", "toggle"), c("bass_boost_level", "slider"), c("preset", "choice"), c("eq", "eq")];
    expect(ids(sound)).toEqual([
      ["level", "volume", "mute"],
      ["feature", "spatial", undefined],
      ["feature", "bass_boost", "bass_boost_level"],
      ["equalizer", "eq", undefined, "preset"],
    ]);
  });

  it("does the same for the microphone and headset", () => {
    const mic = [c("mic_volume", "slider"), c("mic_mute", "toggle"), c("mic_eq", "toggle"), c("mic_preset", "choice"), c("mic_eq_gains", "eq")];
    expect(ids(mic)).toEqual([
      ["level", "mic_volume", "mic_mute"],
      ["equalizer", "mic_eq_gains", "mic_eq", "mic_preset"],
    ]);
    expect(ids([c("sidetone", "slider"), c("auto_off", "toggle"), c("auto_off_minutes", "slider")])).toEqual([
      ["feature", "auto_off", "auto_off_minutes"],
      ["single", "sidetone"],
    ]);
  });

  it("shows every control exactly once, whatever it is", () => {
    const odd = [c("mystery", "choice"), c("lonely_level", "slider"), c("thing", "toggle"), c("other_eq", "eq")];
    expect(arrange(odd).map(sectionKey).sort()).toEqual(["lonely_level", "mystery", "other_eq", "thing"]);
  });
});
