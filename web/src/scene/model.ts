/**
 * The headset. The model is one small file, `assets/headset.glb`, with its own build script kept
 * outside the web app. Here the parts the app drives are found by name, and the sound rings,
 * which are not part of the model, are added.
 *
 * About 2.2 units tall, centred on the origin, facing +z. The wearer's left (with the mic) is +x.
 */

import { DoubleSide, FrontSide, Group, Mesh, MeshBasicMaterial, MeshStandardMaterial, TorusGeometry, Vector3, type BufferGeometry, type Material } from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import { buildFocus, type Focus } from "./focus";
import url from "../assets/headset.glb?url";

export const ACCENT = 0x5fd08a;
export const DANGER = 0xff5a4e;

/** Points of the model that the markers and effects are placed on. */
export interface Anchors {
  /** The outer face of the wearer's right cup, the one the camera goes to for sound. */
  sound: Vector3;
  /** The tip of the mic. */
  mic: Vector3;
  /** The top of the headband. */
  headset: Vector3;
  /** The middle of the wearer's right cup and of the left one. */
  cupNear: Vector3;
  cupFar: Vector3;
  /** The middle of the mic foam. */
  micCentre: Vector3;
}

export interface HeadsetModel {
  root: Group;
  anchors: Anchors;
  /** The thin rings on the ear cups. */
  cupLights: MeshStandardMaterial[];
  /** The collar behind the mic foam. */
  micLights: MeshStandardMaterial[];
  /** Turns the parts the open menu is not about into lines. */
  focus: Focus;
  /** Sound rings that leave the cups, one material shared. */
  pulses: Mesh[];
  pulseMaterial: MeshBasicMaterial;
  dispose(): void;
}

export async function loadHeadset(): Promise<HeadsetModel> {
  const file = await new GLTFLoader().loadAsync(url);
  return dress(file.scene);
}

/** Throws if the model lacks a part the app needs, so a bad export fails loudly. */
export function dress(model: Group): HeadsetModel {
  const root = new Group();
  root.add(model);
  root.updateMatrixWorld(true);

  const at = (name: string): Vector3 => {
    const node = model.getObjectByName(name);
    if (!node) throw new Error(`the headset model has no ${name}`);
    return node.getWorldPosition(new Vector3());
  };
  const anchors: Anchors = {
    sound: at("anchor_sound"),
    mic: at("anchor_mic"),
    headset: at("anchor_headset"),
    cupNear: at("fx_cup_R"),
    cupFar: at("fx_cup_L"),
    micCentre: at("fx_mic"),
  };

  const geometries: BufferGeometry[] = [];
  const materials = new Map<string, Material>();
  model.traverse((object) => {
    if (!(object instanceof Mesh)) return;
    geometries.push(object.geometry);
    const material = object.material as Material;
    // The export marks everything two-sided; the model is closed, so half that work is wasted.
    material.side = FrontSide;
    materials.set(material.name, material);
  });
  const focus = buildFocus(model);
  const lights = (name: string): MeshStandardMaterial[] => {
    const found = focus.materials(name).filter((material) => material instanceof MeshStandardMaterial);
    if (!found.length) throw new Error(`the headset model has no ${name} material`);
    return found;
  };
  const cupLights = lights("light_cup");
  const micLights = lights("light_mic");

  // A ring at each cup, in a group mirrored so that +x leads away from the head on both sides.
  const pulseMaterial = new MeshBasicMaterial({ color: ACCENT, transparent: true, opacity: 0, depthWrite: false, side: DoubleSide });
  const pulseGeometry = new TorusGeometry(0.58, 0.007, 8, 72);
  geometries.push(pulseGeometry);
  const pulses = [anchors.cupNear, anchors.cupFar].map((centre, index) => {
    const side = new Group();
    side.position.copy(centre);
    side.scale.x = index ? 1 : -1;
    const ring = new Mesh(pulseGeometry, pulseMaterial);
    ring.rotation.y = Math.PI / 2;
    ring.visible = false;
    side.add(ring);
    root.add(side);
    return ring;
  });

  return {
    root,
    anchors,
    cupLights,
    micLights,
    focus,
    pulses,
    pulseMaterial,
    dispose() {
      focus.dispose();
      for (const geometry of geometries) geometry.dispose();
      for (const material of [...materials.values(), pulseMaterial]) material.dispose();
    },
  };
}
