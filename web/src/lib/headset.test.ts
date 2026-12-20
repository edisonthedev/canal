import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { forgetError, lastError } from "./about";
import { NotPaired, type Control, type Outcome, type State, type Value } from "./canal";
import { Headset, type Bridge } from "./headset.svelte.js";

const toggle: Control = { id: "spatial", group: "Sound", label: "Spatial", kind: "toggle", settle_ms: 800 };
const slider: Control = { id: "volume", group: "Sound", label: "Volume", kind: "slider", settle_ms: 80, min: 0, max: 100, step: 1 };
const preset: Control = { id: "preset", group: "Sound", label: "Preset", kind: "choice", settle_ms: 1000, choices: ["Flat", "Music"] };
const eq: Control = { id: "eq", group: "Sound", label: "Equalizer", kind: "eq", settle_ms: 150, resettable: true };
const FLAT = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

const ON = { connected: true, percent: 80, charge: "discharging", millivolts: 3900 };
const OFF = { connected: false, percent: null, charge: "unknown", millivolts: 0 };

const state = (values: Record<string, Value>, errors: Record<string, string> = {}): State => ({
  battery: { connected: true, percent: 80, charge: "discharging", millivolts: 3900 },
  values,
  errors,
});
const START = () => state({ spatial: false, volume: 50, preset: "Flat", eq: FLAT });

/** A Canal that accepts everything unless a test says otherwise. */
function canal() {
  const sent: [string, Value][] = [];
  const bridge = {
    controls: vi.fn<Bridge["controls"]>(async () => [toggle, slider, preset, eq]),
    state: vi.fn<Bridge["state"]>(async () => START()),
    set: vi.fn<Bridge["set"]>(async (id, value): Promise<Outcome> => {
      sent.push([id, value]);
      return { ok: true, value };
    }),
    resetEq: vi.fn<Bridge["resetEq"]>(async () => ({ ok: true, value: FLAT })),
    battery: vi.fn<Bridge["battery"]>(async () => ON),
    apply: vi.fn<Bridge["apply"]>(async (values) => ({ ok: true, value: { changed: Object.keys(values), values, errors: {} } })),
  };
  return { bridge, sent };
}

async function connected() {
  const fake = canal();
  const lost = vi.fn();
  const headset = new Headset(fake.bridge, lost);
  await headset.refresh();
  return { ...fake, lost, headset };
}

const settle = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const throttled = (ms: number): Outcome => ({ ok: false, error: "slow down", retry_after_ms: ms });

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("applying a profile", () => {
  it("shows what Canal says is held, and names what could not be applied", async () => {
    const { bridge, headset } = await connected();
    bridge.apply.mockResolvedValueOnce({ ok: true, value: { changed: ["spatial"], values: { spatial: true }, errors: { preset: "not one of the available choices" } } });
    expect(await headset.apply({ spatial: true, preset: "Gone" })).toBe("Not applied: Preset");
    expect(headset.values.spatial).toBe(true);
    expect(headset.errors.preset).toContain("not one of");
    expect(headset.applying).toBe(false);
  });

  it("takes no other change meanwhile, and does not mistake the wait for a lost Canal", async () => {
    const { bridge, headset } = await connected();
    let done!: () => void;
    bridge.apply.mockReturnValueOnce(new Promise((resolve) => (done = () => resolve({ ok: true, value: { changed: [], values: {}, errors: {} } }))));
    const applying = headset.apply({ spatial: true });
    expect(headset.applying).toBe(true);
    headset.change(toggle, true);
    headset.change(slider, 10);
    await headset.check();
    expect(bridge.set).not.toHaveBeenCalled();
    expect(bridge.battery).not.toHaveBeenCalled();
    done();
    await applying;
    expect(headset.applying).toBe(false);
  });

  it("waits out a throttle and tries again", async () => {
    const { bridge, headset } = await connected();
    bridge.apply.mockResolvedValueOnce({ ok: false, error: "slow down", retry_after_ms: 500 });
    const applying = headset.apply({ spatial: true });
    await settle(500);
    expect(await applying).toBe("");
    expect(bridge.apply).toHaveBeenCalledTimes(2);
  });

  it("drops a slider value still waiting to be sent, which would undo part of it", async () => {
    const { headset, sent } = await connected();
    headset.change(slider, 10);
    headset.change(slider, 20);
    await headset.apply({ volume: 70 });
    await settle(1000);
    expect(sent).toEqual([["volume", 10]]);
    expect(headset.values.volume).toBe(70);
  });

  it("reports an engine that is not there, and a Canal that is not", async () => {
    const { bridge, headset } = await connected();
    bridge.apply.mockResolvedValueOnce({ ok: false, error: "no engine" });
    expect(await headset.apply({ spatial: true })).toBe("no engine");
    bridge.apply.mockRejectedValueOnce(new TypeError("failed to fetch"));
    expect(await headset.apply({ spatial: true })).toBe("Could not reach Canal.");
    expect(headset.applying).toBe(false);
  });
});

describe("reading", () => {
  it("shows what Canal reports, including what could not be read", async () => {
    const { bridge, headset } = await connected();
    expect(headset.values).toMatchObject({ spatial: false, volume: 50 });
    expect(headset.battery).toMatchObject({ percent: 80 });
    bridge.state.mockResolvedValueOnce(state({ spatial: true }, { volume: "headset is off" }));
    await headset.refresh();
    expect(headset.values.spatial).toBe(true);
    expect(headset.errors.volume).toBe("headset is off");
  });

  it("takes a Canal that reports no version to be 0.9.0", async () => {
    const { bridge } = canal();
    const headset = new Headset(bridge, vi.fn());
    expect(headset.version).toBeNull();
    await headset.refresh();
    expect(headset.version).toBe("0.9.0");
    bridge.state.mockResolvedValueOnce({ ...START(), version: "1.2.3" });
    await headset.refresh();
    expect(headset.version).toBe("1.2.3");
  });

  it("keeps the Razer and Windows versions only when they are version numbers", async () => {
    const { bridge } = canal();
    const headset = new Headset(bridge, vi.fn());
    await headset.refresh();
    // Canal 0.9.0 says neither, and nothing is shown for them.
    expect(headset.razer).toBeNull();
    expect(headset.windows).toBeNull();
    bridge.state.mockResolvedValueOnce({ ...START(), version: "0.10.0", razer: "1.1.42.1", windows: "10.0.26300" });
    await headset.refresh();
    expect([headset.razer, headset.windows]).toEqual(["1.1.42.1", "10.0.26300"]);
    // Anything else in their place is dropped, not shown.
    bridge.state.mockResolvedValueOnce({ ...START(), razer: String.raw`C:\Users\jane\x.dll`, windows: "10.0\nsecret" });
    await headset.refresh();
    expect([headset.razer, headset.windows]).toEqual([null, null]);
  });

  it("notes what last went wrong, without a folder or a key in it", async () => {
    forgetError();
    const { bridge, headset } = await connected();
    bridge.state.mockResolvedValueOnce(state({}, { volume: String.raw`could not load C:\Users\jane\AppData\x.dll with 0123456789abcdef0123456789abcdef` }));
    await headset.refresh();
    expect(lastError()).toBe("could not load [path] with [key]");
    bridge.set.mockResolvedValueOnce({ ok: false, error: "value out of range" });
    headset.change(slider, 500);
    await settle(0);
    expect(lastError()).toBe("value out of range");
  });

  it("fetches the control list again if the first attempt failed", async () => {
    const { bridge } = canal();
    bridge.controls.mockRejectedValueOnce(new TypeError("failed to fetch"));
    const headset = new Headset(bridge, vi.fn());
    await expect(headset.refresh()).rejects.toThrow();
    expect(headset.reading).toBe(false);
    await headset.refresh();
    await headset.refresh();
    expect(headset.controls).toHaveLength(4);
    expect(bridge.controls).toHaveBeenCalledTimes(2);
  });

  it("does not overwrite something the user changed while it was reading", async () => {
    const { bridge, headset } = await connected();
    let answer!: (s: State) => void;
    bridge.state.mockReturnValueOnce(new Promise<State>((resolve) => (answer = resolve)));
    const reading = headset.refresh();
    headset.preview("volume", 70);
    answer(START());
    await reading;
    expect(headset.values.volume).toBe(70);
  });
});

describe("switches", () => {
  it("lock while Canal applies them and ignore presses meanwhile", async () => {
    const { sent, headset } = await connected();
    headset.change(toggle, true);
    headset.change(toggle, false);
    await settle(0);
    expect(headset.locked.spatial).toBe(true);
    await settle(799);
    headset.change(toggle, false);
    expect(sent).toEqual([["spatial", true]]);
    await settle(1);
    expect(headset.locked.spatial).toBe(false);
    expect(headset.values.spatial).toBe(true);
  });

  it("show what the device reports, not what was asked", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockResolvedValueOnce({ ok: true, value: false });
    headset.change(toggle, true);
    await settle(0);
    expect(headset.values.spatial).toBe(false);
  });

  it("stay where they were put when Canal says not yet, and are sent when it will take them", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockResolvedValueOnce(throttled(3000));
    headset.change(toggle, true);
    await settle(0);
    expect(headset.values.spatial).toBe(true);
    expect(headset.errors.spatial).toBe("");
    await settle(2999);
    expect(headset.locked.spatial).toBe(true);
    expect(bridge.set).toHaveBeenCalledTimes(1);
    await settle(1);
    expect(bridge.set).toHaveBeenCalledTimes(2);
    await settle(800);
    expect(headset.locked.spatial).toBe(false);
    expect(headset.values.spatial).toBe(true);
  });

  it("go back and say why if Canal never takes them", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockResolvedValue(throttled(1000));
    headset.change(toggle, true);
    await settle(60_000);
    expect(bridge.set).toHaveBeenCalledTimes(5);
    expect(headset.values.spatial).toBe(false);
    expect(headset.errors.spatial).toBe("slow down");
    expect(headset.locked.spatial).toBe(false);
  });

  it("go back at once when Canal refuses for good", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockResolvedValueOnce({ ok: false, error: "the headset did not answer" });
    headset.change(toggle, true);
    await settle(1000);
    expect(headset.values.spatial).toBe(false);
    expect(headset.errors.spatial).toBe("the headset did not answer");
    expect(bridge.set).toHaveBeenCalledTimes(1);
  });
});

describe("the ladder", () => {
  const heavy: Control = { ...toggle, id: "bass_boost", settle_ms: 500, heavy: true };
  const other: Control = { ...heavy, id: "mic_eq" };
  const paced = (value: Value, level: number, hold_ms: number): Outcome => ({ ok: true, value, pace: { level, hold_ms } });

  async function onTheLadder(level: number, hold_ms: number) {
    const fake = await connected();
    fake.bridge.controls.mockResolvedValue([heavy, other, slider, eq]);
    fake.bridge.set.mockResolvedValueOnce(paced(true, level, hold_ms));
    fake.headset.change(heavy, true);
    await settle(0);
    return fake;
  }

  it("is not there for ordinary use", async () => {
    const { headset } = await connected();
    headset.change(heavy, true);
    await settle(0);
    expect(headset.slowed).toBe(0);
    expect(headset.held).toBe(0);
    expect(headset.waiting(other)).toBe(false);
  });

  it("locks the heavy controls for the gap while slowed, and leaves sliders alone", async () => {
    const { bridge, headset } = await onTheLadder(1, 1200);
    expect(headset.waiting(other)).toBe(true);
    expect(headset.waiting(slider)).toBe(false);
    headset.change(other, true);
    headset.change(slider, 70);
    await settle(1199);
    expect(bridge.set.mock.calls.map(([id]) => id)).toEqual(["bass_boost", "volume"]);
    await settle(1);
    expect(headset.waiting(other)).toBe(false);
    headset.change(other, true);
    expect(bridge.set).toHaveBeenLastCalledWith("mic_eq", true);
  });

  it("knows how much of a wait is left, for whatever starts showing it late", async () => {
    const { headset } = await onTheLadder(3, 8000);
    expect(headset.cooling).toBe(8000);
    await settle(5000);
    expect(headset.readyAt - Date.now()).toBe(3000);
    await settle(3000);
    expect(headset.cooling).toBe(0);
  });
  it("sends no profile while slowed or held", async () => {
    for (const level of [1, 3]) {
      const { headset, bridge } = await onTheLadder(level, 1200);
      await headset.apply({ spatial: false });
      expect(bridge.apply).not.toHaveBeenCalled();
      await settle(1200);
      await headset.apply({ spatial: false });
      expect(bridge.apply).toHaveBeenCalledOnce();
    }
  });

  it("locks everything while held, then lets go", async () => {
    const { bridge, headset } = await onTheLadder(3, 8000);
    expect(headset.held).toBe(8000);
    expect(headset.waiting(slider)).toBe(true);
    headset.change(other, true);
    await headset.resetEq(eq);
    expect(bridge.set).toHaveBeenCalledTimes(1);
    expect(bridge.resetEq).not.toHaveBeenCalled();
    await settle(8000);
    expect(headset.held).toBe(0);
    headset.change(other, true);
    expect(bridge.set).toHaveBeenCalledTimes(2);
  });

  it("is not stretched by answers that arrive during a wait", async () => {
    const { bridge, headset } = await onTheLadder(3, 8000);
    await settle(6000);
    bridge.resetEq.mockResolvedValue({ ok: false, error: "slow down", retry_after_ms: 2000, pace: { level: 3, hold_ms: 2000 } });
    bridge.set.mockResolvedValueOnce({ ok: false, error: "slow down", retry_after_ms: 2000, pace: { level: 3, hold_ms: 2000 } });
    headset.change(slider, 70);
    expect(headset.held).toBe(8000);
    await settle(2000);
    expect(headset.held).toBe(0);
  });

  it("sends an equalizer reset when Canal will take it", async () => {
    const { bridge, headset } = await connected();
    bridge.resetEq.mockResolvedValueOnce({ ok: false, error: "slow down", retry_after_ms: 2000 });
    const reset = headset.resetEq(eq);
    await settle(2000);
    await reset;
    expect(bridge.resetEq).toHaveBeenCalledTimes(2);
    expect(headset.errors.eq).toBe("");
  });
});

describe("sliders", () => {
  it("send only the newest position once the control has settled", async () => {
    const { sent, headset } = await connected();
    for (const value of [51, 52, 53, 60]) headset.change(slider, value);
    await settle(0);
    expect(headset.values.volume).toBe(60);
    await settle(1000);
    expect(sent).toEqual([["volume", 51], ["volume", 60]]);
    expect(headset.locked.volume).toBe(false);
  });

  it("try again after being paced, with the newest position", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockResolvedValueOnce(throttled(500));
    headset.change(slider, 60);
    await settle(0);
    headset.change(slider, 65);
    await settle(499);
    expect(bridge.set).toHaveBeenCalledTimes(1);
    await settle(1);
    expect(bridge.set).toHaveBeenLastCalledWith("volume", 65);
    expect(headset.errors.volume).toBe("");
  });

  it("go back when the change fails for good", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockResolvedValueOnce({ ok: false, error: "the headset did not answer" });
    headset.change(slider, 90);
    headset.change(slider, 95);
    await settle(1000);
    expect(headset.values.volume).toBe(50);
    expect(headset.errors.volume).toBe("the headset did not answer");
    expect(bridge.set).toHaveBeenCalledTimes(1);
  });
});

describe("presets and the equalizer", () => {
  it("read everything again after a preset changes", async () => {
    const { bridge, headset } = await connected();
    bridge.state.mockResolvedValueOnce(state({ preset: "Music", eq: [3, 2, 1, 0, 0, 0, 0, 1, 2, 3] }));
    headset.change(preset, "Music");
    await settle(0);
    expect(bridge.state).toHaveBeenCalledTimes(2);
    expect(headset.values.eq).toEqual([3, 2, 1, 0, 0, 0, 0, 1, 2, 3]);
  });

  it("do not take band changes while a reset is running", async () => {
    const { sent, headset } = await connected();
    const reset = headset.resetEq(eq);
    headset.change(eq, [1, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    await reset;
    await settle(150);
    expect(sent).toEqual([]);
    expect(headset.locked.eq).toBe(false);
  });
});

describe("losing Canal", () => {
  it("says so and puts the control back when it cannot be reached", async () => {
    const { bridge, lost, headset } = await connected();
    bridge.set.mockRejectedValueOnce(new TypeError("failed to fetch"));
    headset.change(toggle, true);
    await settle(0);
    expect(headset.values.spatial).toBe(false);
    expect(headset.errors.spatial).toBe("Could not reach Canal.");
    expect(headset.locked.spatial).toBe(false);
    expect(lost).not.toHaveBeenCalled();
  });

  it("reports that the pairing is over", async () => {
    const { bridge, lost, headset } = await connected();
    bridge.set.mockRejectedValueOnce(new NotPaired());
    headset.change(toggle, true);
    await settle(0);
    expect(lost).toHaveBeenCalledOnce();
  });

  it("notices at once when a change cannot be delivered", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockRejectedValue(new TypeError("failed to fetch"));
    bridge.battery.mockRejectedValue(new TypeError("failed to fetch"));
    headset.change(toggle, true);
    await settle(0);
    expect(headset.reachable).toBe(false);
  });

  it("keeps the screen if only the change was lost", async () => {
    const { bridge, headset } = await connected();
    bridge.set.mockRejectedValueOnce(new TypeError("failed to fetch"));
    headset.change(toggle, true);
    await settle(0);
    expect(headset.reachable).toBe(true);
    await headset.check();
    expect(bridge.state).toHaveBeenCalledTimes(2);
    expect(headset.errors.spatial).toBe("");
  });

  it("reads everything once Canal answers after a first reading that failed", async () => {
    const { bridge } = canal();
    bridge.state.mockRejectedValueOnce(new TypeError("failed to fetch"));
    const headset = new Headset(bridge, vi.fn());
    await expect(headset.refresh()).rejects.toThrow();
    await headset.check();
    expect(headset.values.volume).toBe(50);
  });

  it("asks for the lists of choices again if they came back empty", async () => {
    const { bridge } = canal();
    bridge.controls.mockResolvedValueOnce([toggle, { ...preset, choices: [] }]);
    const headset = new Headset(bridge, vi.fn());
    await headset.refresh();
    await headset.refresh();
    expect(headset.controls.find((c) => c.id === "preset")?.choices).toEqual(["Flat", "Music"]);
  });

  it("reads again on return to the page, but not after a glance away", async () => {
    const { bridge, headset } = await connected();
    await settle(5_000);
    await headset.wake();
    expect(bridge.state).toHaveBeenCalledTimes(1);
    await settle(60_000);
    await headset.wake();
    expect(bridge.state).toHaveBeenCalledTimes(2);
  });

  it("does not ask twice at once", async () => {
    const { bridge, headset } = await connected();
    await Promise.all([headset.check(), headset.check()]);
    expect(bridge.battery).toHaveBeenCalledTimes(1);
  });

  it("sends nothing more once closed", async () => {
    const { sent, headset } = await connected();
    headset.change(slider, 60);
    headset.change(slider, 70);
    await settle(0);
    headset.close();
    headset.change(toggle, true);
    await settle(1000);
    expect(sent).toEqual([["volume", 60]]);
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe("watching for the headset", () => {
  it("is present after a reading that reached it, and unknown before", async () => {
    const { bridge } = canal();
    const headset = new Headset(bridge, vi.fn());
    expect(headset.present).toBeNull();
    await headset.refresh();
    expect(headset.present).toBe(true);
  });

  it.each([OFF, { error: "no fresh reply (headset off or out of range?)" }])("takes two misses to call it off: %o", async (miss) => {
    const { bridge, headset } = await connected();
    bridge.battery.mockResolvedValue(miss);
    await headset.check();
    expect(headset.present).toBe(true);
    await headset.check();
    expect(headset.present).toBe(false);
  });

  it("is not thrown by a single bad reading", async () => {
    const { bridge, headset } = await connected();
    bridge.battery.mockResolvedValueOnce(OFF);
    await headset.check();
    await headset.check();
    bridge.battery.mockResolvedValueOnce(OFF);
    await headset.check();
    expect(headset.present).toBe(true);
  });

  it("reads everything again when the headset comes back", async () => {
    const { bridge, headset } = await connected();
    bridge.battery.mockResolvedValue(OFF);
    await headset.check();
    await headset.check();
    bridge.battery.mockResolvedValue(ON);
    bridge.state.mockClear();
    await headset.check();
    expect(headset.present).toBe(true);
    expect(bridge.state).toHaveBeenCalledOnce();
  });

  it("notices when Canal stops answering, and when it answers again", async () => {
    const { bridge, headset } = await connected();
    bridge.battery.mockRejectedValue(new TypeError("failed to fetch"));
    await headset.check();
    expect(headset.reachable).toBe(true);
    await headset.check();
    expect(headset.reachable).toBe(false);
    bridge.battery.mockResolvedValue(ON);
    await headset.check();
    expect(headset.reachable).toBe(true);
  });

  it("reports that the pairing is over", async () => {
    const { bridge, headset, lost } = await connected();
    bridge.battery.mockRejectedValue(new NotPaired());
    await headset.check();
    expect(lost).toHaveBeenCalledOnce();
  });
});
