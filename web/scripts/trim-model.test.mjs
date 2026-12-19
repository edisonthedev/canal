import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import { draw, grid, poses, primitives, readGlb } from "./model-visibility.mjs";

const load = (path) => readGlb(readFileSync(fileURLToPath(new URL(path, import.meta.url))));
const source = load("../model/headset.full.glb");
const trimmed = load("../src/assets/headset.glb");
const exact = primitives(source);
const shipped = primitives(trimmed);
// The shipped normals are rounded to a byte. Round the full model's the same way, so that the
// pictures differ only if triangles are missing.
const full = exact.map((p) => ({ ...p, normal: p.normal.map((n) => Math.round(n * 127) / 127) }));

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

  it("keeps every surface direction to within one step of a byte", () => {
    const at = (p, v) => `${p.name} ${p.local[v * 3]} ${p.local[v * 3 + 1]} ${p.local[v * 3 + 2]}`;
    const normals = new Map();
    for (const p of exact) {
      for (let v = 0; v < p.local.length / 3; v++) normals.set(at(p, v), [...(normals.get(at(p, v)) ?? []), p.normal.subarray(v * 3, v * 3 + 3)]);
    }
    let worst = 0;
    for (const p of shipped) {
      for (let v = 0; v < p.local.length / 3; v++) {
        const off = (normals.get(at(p, v)) ?? []).map((n) => Math.max(...[0, 1, 2].map((axis) => Math.abs(n[axis] - p.normal[v * 3 + axis]))));
        worst = Math.max(worst, Math.min(Infinity, ...off));
      }
    }
    expect(worst).toBeLessThanOrEqual(1 / 127);
  });

  it("is the smaller of the two, with every named node still in place", () => {
    const triangles = (prims) => prims.reduce((sum, p) => sum + p.index.length / 3, 0);
    expect(triangles(shipped)).toBeLessThan(triangles(full));
    // A part no camera can see loses its triangles, but the app still finds it by name.
    const placed = (glb) => glb.json.nodes.map(({ name, translation, children }) => ({ name, translation, children }));
    expect(placed(trimmed)).toEqual(placed(source));
  });
});
