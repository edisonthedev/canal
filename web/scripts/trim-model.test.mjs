import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { draw, grid, poses, primitives, readGlb } from "./model-visibility.mjs";

const load = (path) => readGlb(readFileSync(fileURLToPath(new URL(path, import.meta.url))));
const source = load("../model/headset.full.glb");
const trimmed = load("../src/assets/headset.glb");
const full = primitives(source);
const shipped = primitives(trimmed);

const SIZE = 500;
/** The app's views and the halfway points between them. */
const LOOKS = poses(grid(2));

/** Pixels where the shipped model would not draw what the full one does. */
function differences(pose) {
  const before = draw(full, pose, 1, SIZE);
  const after = draw(shipped, pose, 1, SIZE);
  const pairs = [[before.front, after.front], [before.rim, after.rim], ...before.solo.map((picture, i) => [picture, after.solo[i]])];
  let count = 0;
  for (const [a, b] of pairs) for (let i = 0; i < a.length; i++) if (Math.abs(a[i] - b[i]) > 1e-6) count++;
  return count;
}

describe("the trimmed headset model", () => {
  it("draws what the full model draws from every camera view of the app", () => {
    // If this fails, the model or the views have changed: run `pnpm run trim`.
    for (const pose of LOOKS) expect(differences(pose), JSON.stringify(pose)).toBe(0);
  }, 60_000);

  it("is checked by a test that notices missing triangles", () => {
    // From behind, which the app never shows, the cuts are there to see.
    expect(differences({ ...LOOKS[0], yaw: LOOKS[0].yaw + Math.PI })).toBeGreaterThan(100);
  });

  it("is the smaller of the two, with every named node still in place", () => {
    const triangles = (prims) => prims.reduce((sum, p) => sum + p.index.length / 3, 0);
    expect(triangles(shipped)).toBeLessThan(triangles(full));
    // A part no camera can see loses its triangles, but the app still finds it by name.
    const placed = (glb) => glb.json.nodes.map(({ name, translation, children }) => ({ name, translation, children }));
    expect(placed(trimmed)).toEqual(placed(source));
  });
});
