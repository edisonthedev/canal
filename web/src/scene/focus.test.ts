import { LineSegments, Mesh, type Material } from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { describe, expect, it } from "vitest";
import file from "../assets/headset.glb?inline";
import { dress, type HeadsetModel } from "./model";
import type { View } from "./motion";

async function load(): Promise<HeadsetModel> {
  const bytes = Uint8Array.from(atob(file.slice(file.indexOf(",") + 1)), (c) => c.charCodeAt(0));
  const parsed = await new GLTFLoader().parseAsync(bytes.buffer, "");
  return dress(parsed.scene);
}

function settle(headset: HeadsetModel, view: View) {
  for (let i = 0; i < 300; i++) headset.focus.update(1 / 60, view, false);
}

/** Whether the named part of the model is drawn solid: true only if every mesh in it is. */
function solid(headset: HeadsetModel, name: string): boolean {
  const shown: boolean[] = [];
  headset.root.getObjectByName(name)!.traverse((object) => {
    if (object instanceof Mesh && object.userData.solid) shown.push((object.material as Material).visible);
  });
  expect(shown.length).toBeGreaterThan(0);
  return shown.every(Boolean);
}

function lines(headset: HeadsetModel): number {
  let count = 0;
  headset.root.traverse((object) => {
    if (object instanceof LineSegments && (object.material as Material).visible) count++;
  });
  return count;
}

const PARTS = ["cushion_R", "plate_R", "cushion_L", "yoke_R", "headband", "mic_foam", "mic_boom"];
const solidParts = (headset: HeadsetModel) => PARTS.filter((name) => solid(headset, name));

describe("drawing the rest as lines", () => {
  it("keeps only the part the open menu is about solid", async () => {
    const headset = await load();
    settle(headset, "sound");
    expect(solidParts(headset)).toEqual(["cushion_R", "plate_R"]);
    settle(headset, "mic");
    expect(solidParts(headset)).toEqual(["mic_foam", "mic_boom"]);
  });

  it.each(["home", "headset"] as const)("shows the whole headset, and no lines, in the %s view", async (view) => {
    const headset = await load();
    settle(headset, "sound");
    settle(headset, view);
    expect(solidParts(headset)).toEqual(PARTS);
    expect(lines(headset)).toBe(0);
  });

  it("comes to rest once it has faded", async () => {
    const headset = await load();
    expect(headset.focus.update(1 / 60, "sound", false)).toBe(true);
    settle(headset, "sound");
    expect(headset.focus.update(1 / 60, "sound", false)).toBe(false);
    expect(lines(headset)).toBeGreaterThan(0);
  });
});
