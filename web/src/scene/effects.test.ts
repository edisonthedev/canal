import { Group, Vector3 } from "three";
import { describe, expect, it } from "vitest";
import { buildEffects } from "./effects";
import type { View } from "./motion";

function setup() {
  const root = new Group();
  const effects = buildEffects(root, new Vector3(0.4, -1, 0.9), 0xffffff);
  effects.set(["spatial", "voice"]);
  const settle = (view: View) => {
    for (let i = 0; i < 300; i++) effects.update(1 / 60, i / 60, view, false);
  };
  const widths = () => root.children.filter((g) => g.visible).map((g) => g.scale.x);
  return { effects, settle, widths };
}

describe("effects around the model", () => {
  it("draw in when the camera goes elsewhere, and come back whole", () => {
    const { settle, widths } = setup();
    settle("home");
    // A ring at each cup, one mirrored, and the voice arcs at the mic.
    expect(widths().sort()).toEqual([-1, 1, 1]);
    settle("sound");
    expect(widths()).toEqual([-1]);
    settle("mic");
    expect(widths()).toEqual([1]);
    settle("home");
    expect(widths().sort()).toEqual([-1, 1, 1]);
  });

  it("come to rest once faded in", () => {
    const { effects, settle } = setup();
    settle("home");
    expect(effects.update(1 / 60, 9, "home", false)).toBe(false);
  });
});
