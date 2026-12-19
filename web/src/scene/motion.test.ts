import { describe, expect, it } from "vitest";
import { VIEWS, approach, fit } from "./motion";

describe("camera motion", () => {
  it("arrives exactly, so rendering can stop", () => {
    let value = 0;
    let frames = 0;
    while (value !== 1 && frames < 1000) {
      value = approach(value, 1, 1 / 60, 7);
      frames++;
    }
    expect(value).toBe(1);
    expect(frames).toBeLessThan(90);
  });

  it("moves the same amount in a second at any frame rate", () => {
    const run = (fps: number) => Array.from({ length: fps / 2 }).reduce<number>((v) => approach(v, 10, 1 / fps, 5), 0);
    expect(run(30)).toBeCloseTo(run(120), 5);
  });

  it("steps back on narrow screens only", () => {
    expect(fit(5, 1.6)).toBe(5);
    expect(fit(5, 0.7)).toBeGreaterThan(5);
  });

  it("has a pose for every view", () => {
    expect(Object.keys(VIEWS).sort()).toEqual(["headset", "home", "mic", "sound"]);
  });
});
