import { render } from "svelte/server";
import { describe, expect, it, vi } from "vitest";
import type { Control, Value } from "./canal";
import Row from "./Control.svelte";
import { Headset, type Bridge } from "./headset.svelte.js";

const bridge = { controls: vi.fn(), state: vi.fn(), set: vi.fn(), resetEq: vi.fn() } as unknown as Bridge;

function draw(control: Partial<Control> & Pick<Control, "kind">, value?: Value, error = "") {
  const full: Control = { id: "x", group: "Sound", label: "A control", settle_ms: 100, ...control };
  const headset = new Headset(bridge, () => {});
  if (value !== undefined) headset.preview("x", value);
  headset.errors.x = error;
  return render(Row, { props: { control: full, headset } }).body;
}

describe("a control", () => {
  it("is a switch for a toggle, showing its state", () => {
    expect(draw({ kind: "toggle" }, true)).toMatch(/role="switch"[^>]*checked/);
    expect(draw({ kind: "toggle" }, false)).not.toMatch(/role="switch"[^>]*checked/);
  });

  it("is disabled, with the reason, when it could not be read", () => {
    const html = draw({ kind: "toggle" }, undefined, "headset is off");
    expect(html).toContain("disabled");
    expect(html).toContain("headset is off");
  });

  it("is a slider within Canal's range", () => {
    const html = draw({ kind: "slider", min: -80, max: -10, step: 1 }, -40);
    expect(html).toContain('min="-80"');
    expect(html).toContain('max="-10"');
    expect(html).toContain(">-40<");
  });

  it("shows a few choices as buttons, and keeps a current value that is not among them", () => {
    const html = draw({ kind: "choice", choices: ["Flat", "Music"] }, "Custom");
    expect(html.match(/role="radio"/g)).toHaveLength(3);
    expect(html).toMatch(/aria-checked="true"[^>]*>Custom</);
  });

  it("shows a long list as one button that opens a search", () => {
    const html = draw({ kind: "choice", choices: Array.from({ length: 40 }, (_, i) => `Preset ${i}`) }, "Preset 7");
    expect(html).not.toContain('role="radio"');
    expect(html).toContain('aria-haspopup="listbox"');
    expect(html).toContain("Preset 7");
  });

  it("uses a short name where the app has one, and Canal's label otherwise", () => {
    expect(draw({ id: "x", kind: "toggle", label: "Something new" }, true)).toContain("Something new");
  });

  it("is ten bands for an equalizer, with a reset where Canal has one", () => {
    const html = draw({ kind: "eq", resettable: true }, [1, 0, 0, 0, 0, 0, 0, 0, 0, -1]);
    expect(html.match(/type="range"/g)).toHaveLength(10);
    expect(html).toContain("16k");
    expect(html).toContain(">Reset</button>");
    expect(draw({ kind: "eq" }, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0])).not.toContain("Reset");
  });
});
