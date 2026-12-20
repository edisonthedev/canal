import { describe, expect, it } from "vitest";
import type { Control, Value } from "./canal";
import { MAX_PROFILES, activeProfile, differences, loadProfiles, nextName, saveProfiles, snapshot, type Profile, type Saved } from "./profiles";

const control = (id: string, kind: Control["kind"], extra: Partial<Control> = {}): Control => ({ id, kind, group: "Sound", label: id, settle_ms: 80, profile: true, ...extra });
const CONTROLS = [
  control("spatial", "toggle"),
  control("gate", "slider", { min: -80, max: -10 }),
  control("preset", "choice", { choices: ["Flat", "Music"] }),
  control("eq", "eq"),
  control("volume", "slider", { min: 0, max: 100, profile: false }),
];
const FLAT = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const NOW: Record<string, Value> = { spatial: true, gate: -40, preset: "Music", eq: FLAT, volume: 60 };

const profile = (id: string, values: Record<string, Value> = snapshot(CONTROLS, NOW)): Profile => ({ id, name: id, values });
const saved = (profiles: Profile[], last: string | null = null): Saved => ({ profiles, last });

/** Stands in for `localStorage`. */
function store(text: string | null = null) {
  return { getItem: () => text, setItem: (_: string, value: string) => void (text = value) };
}

describe("what a profile holds", () => {
  it("is every marked setting, and not the volume", () => {
    expect(snapshot(CONTROLS, NOW)).toEqual({ spatial: true, gate: -40, preset: "Music", eq: FLAT });
  });

  it("leaves out what Canal would refuse or could not read", () => {
    expect(snapshot(CONTROLS, { spatial: null, gate: -90, preset: "Custom (1)", eq: [1, 2] })).toEqual({});
  });

  it("copies the equalizer, so later changes do not move the saved one", () => {
    const bands = [...FLAT];
    const kept = snapshot(CONTROLS, { eq: bands });
    bands[0] = 5;
    expect(kept.eq).toEqual(FLAT);
  });
});

describe("drifting", () => {
  it("lists what no longer matches, ignoring what a profile does not hold", () => {
    expect(differences(profile("a"), CONTROLS, { ...NOW, volume: 1 })).toEqual([]);
    expect(differences(profile("a"), CONTROLS, { ...NOW, spatial: false, eq: [1, ...FLAT.slice(1)] })).toEqual(["spatial", "eq"]);
  });

  it("marks the matching profile, preferring the one used last", () => {
    const both = saved([profile("a"), profile("b")], "b");
    expect(activeProfile(both, CONTROLS, NOW)).toEqual({ id: "b", changed: false });
  });

  it("marks another that matches over the last used one that does not", () => {
    const two = saved([profile("a"), profile("b", { spatial: false })], "b");
    expect(activeProfile(two, CONTROLS, NOW)).toEqual({ id: "a", changed: false });
  });

  it("keeps the last used one marked as changed when nothing matches", () => {
    expect(activeProfile(saved([profile("a")], "a"), CONTROLS, { ...NOW, gate: -20 })).toEqual({ id: "a", changed: true });
    expect(activeProfile(saved([profile("a")]), CONTROLS, { ...NOW, gate: -20 })).toEqual({ id: null, changed: false });
  });

  it("claims nothing for a profile there is nothing to compare with", () => {
    expect(activeProfile(saved([profile("a", {})], "a"), CONTROLS, NOW)).toEqual({ id: null, changed: false });
  });
});

describe("keeping them in the browser", () => {
  it("reads back what it wrote", () => {
    const kept = store();
    expect(saveProfiles(saved([profile("a")], "a"), kept)).toBe(true);
    expect(loadProfiles(kept)).toEqual(saved([profile("a")], "a"));
  });

  it("starts empty from nothing, or from something that is not its own", () => {
    for (const text of [null, "", "not json", "3", "[]", '{"profiles":3}']) {
      expect(loadProfiles(store(text)), String(text)).toEqual(saved([]));
    }
  });

  it("drops what is damaged and caps what is kept", () => {
    const good = (n: number) => ({ id: `${n}`, name: `n${n}`, values: { spatial: true, odd: { nested: 1 } } });
    const items = [null, 4, { id: 1, name: "x", values: {} }, { id: "y", name: "  ", values: {} }, good(0), good(0), ...Array.from({ length: 10 }, (_, i) => good(i + 1))];
    const read = loadProfiles(store(JSON.stringify({ profiles: items, last: 7 })));
    expect(read.profiles).toHaveLength(MAX_PROFILES);
    expect(read.profiles[0]).toEqual({ id: "0", name: "n0", values: { spatial: true } });
    expect(read.last).toBeNull();
  });

  it("says when the browser will not keep them", () => {
    const full = { setItem: () => { throw new Error("full"); } };
    expect(saveProfiles(saved([]), full)).toBe(false);
  });

  it("names a new one without repeating a name", () => {
    expect(nextName([])).toBe("Profile 1");
    expect(nextName([{ id: "a", name: "Profile 2", values: {} }])).toBe("Profile 3");
  });
});
