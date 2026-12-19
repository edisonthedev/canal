import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { describe, expect, it } from "vitest";
import file from "../assets/headset.glb?inline";
import { dress } from "./model";

/** The model that ships, read the way the app reads it. A new export has to pass this. */
async function load() {
  const bytes = Uint8Array.from(atob(file.slice(file.indexOf(",") + 1)), (c) => c.charCodeAt(0));
  const parsed = await new GLTFLoader().parseAsync(bytes.buffer, "");
  return dress(parsed.scene);
}

describe("the headset model", () => {
  it("has every part the app places things on, where the app expects it", async () => {
    const { anchors, cupLights, micLights } = await load();
    // The wearer's right is -x and their left, with the mic, is +x.
    expect(anchors.sound.x).toBeLessThan(anchors.cupNear.x);
    expect(anchors.cupNear.x).toBeLessThan(0);
    expect(anchors.cupFar.x).toBeGreaterThan(0);
    expect(anchors.headset.y).toBeGreaterThan(anchors.cupNear.y);
    // The mic reaches forward from the left cup.
    expect(anchors.micCentre.x).toBeGreaterThan(0);
    expect(anchors.mic.z).toBeGreaterThan(anchors.micCentre.z);
    // Muting one must not colour the other.
    expect(cupLights.filter((light) => micLights.includes(light))).toEqual([]);
  });

  it("refuses a model with a part missing", async () => {
    const { root } = await load();
    const model = root.children[0]!;
    model.getObjectByName("anchor_mic")!.removeFromParent();
    expect(() => dress(model as Parameters<typeof dress>[0])).toThrow("anchor_mic");
  });
});
