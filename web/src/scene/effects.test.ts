import { Group, Vector3 } from "three";
import { describe, expect, it } from "vitest";
import { buildEffects } from "./effects";
import type { View } from "./motion";

function setup() {
  const root = new Group();
  const places = { cupNear: new Vector3(-0.8, -0.5, 0), cupFar: new Vector3(0.8, -0.5, 0), micCentre: new Vector3(0.4, -0.7, 1.7) };
  const effects = buildEffects(root, places, 0xffffff);
  effects.set(["spatial", "voice"]);
  const settle = (view: View) => {
    for (let i = 0; i < 300; i++) effects.update(1 / 60, i / 60, view, false);
  };
  // Which way each visible group faces: the two cups are mirror images.
  const widths = () => root.children.filter((g) => g.visible).map((g) => Math.sign(g.scale.x));
  return { effects, settle, widths };
}

describe("effects around the model", () => {
  it("show only in the menu they belong to", () => {
    const { settle, widths } = setup();
    settle("sound");
    // The ring at the cup the camera is on.
    expect(widths()).toEqual([-1]);
    settle("mic");
    // The voice arcs.
    expect(widths()).toEqual([1]);
    settle("sound");
    expect(widths()).toEqual([-1]);
  });

  it.each(["home", "headset"] as const)("stay away in the %s view", (view) => {
    const { effects, settle, widths } = setup();
    // Not even for a frame before the first menu is opened.
    effects.update(1 / 60, 0, view, false);
    expect(widths()).toEqual([]);
    expect(effects.showing()).toBe(false);
    settle("sound");
    settle(view);
    expect(widths()).toEqual([]);
    // Nothing to animate, so no frames are drawn for them.
    expect(effects.showing()).toBe(false);
  });

  it("come to rest once faded in", () => {
    const { effects, settle } = setup();
    settle("sound");
    expect(effects.showing()).toBe(true);
    expect(effects.update(1 / 60, 9, "sound", false)).toBe(false);
  });
});
