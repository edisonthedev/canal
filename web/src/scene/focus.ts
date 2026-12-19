/**
 * Draws the eye to what the open menu is about: that part of the headset stays solid and the rest
 * turns to lines. The sound menu keeps the wearer's right cup, the mic menu keeps the mic, and
 * elsewhere the whole headset is solid.
 */

import {
  BackSide,
  EdgesGeometry,
  LineBasicMaterial,
  LineSegments,
  Mesh,
  MeshBasicMaterial,
  type BufferGeometry,
  type Material,
  type Object3D,
} from "three";
import { approach, type View } from "./motion";

/** The pieces of the headset that can be solid or lines independently of each other. */
type Region = "cup" | "mic" | "rest";

const SOLID: Record<View, Record<Region, number>> = {
  home: { cup: 1, mic: 1, rest: 1 },
  headset: { cup: 1, mic: 1, rest: 1 },
  sound: { cup: 1, mic: 0, rest: 0 },
  mic: { cup: 0, mic: 1, rest: 0 },
};

const RATE = 6;
const LINE_COLOUR = 0x9aa6b8;
const OPACITY = { crease: 0.22, outline: 0.5 };
/** How far the outline stands out from the surface, in model units. */
const OUTLINE = 0.006;
/** Edges sharper than this many degrees count as creases. */
const CREASE_DEGREES = 25;

export interface Focus {
  /** Advances the crossfade by `seconds`. True while it is still changing. */
  update(seconds: number, view: View, instant: boolean): boolean;
  /** Every copy of the model's material of this name: each region has its own. */
  materials(name: string): Material[];
  dispose(): void;
}

interface Layer {
  solid: number;
  surfaces: Map<Material, Material>;
  lines: { material: Material; opacity: number }[];
  /** Writes depth only, so lines on the far side of a hollow part stay hidden. */
  mask: MeshBasicMaterial;
}

/**
 * The back faces of a surface pushed outward show only as a rim round it: the silhouette of smooth
 * parts, which have no creases to draw. It is done on the graphics card, from the model's own
 * geometry, so no copy of the model is needed.
 */
function outlineMaterial(): MeshBasicMaterial {
  const material = new MeshBasicMaterial({ color: LINE_COLOUR, side: BackSide, transparent: true, depthWrite: false, toneMapped: false, visible: false });
  material.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader.replace("#include <begin_vertex>", `#include <begin_vertex>
transformed += normal * ${OUTLINE};`);
  };
  return material;
}

export function buildFocus(model: Object3D): Focus {
  const geometries: BufferGeometry[] = [];
  const made: Material[] = [];
  const keep = <T extends Material>(material: T): T => (made.push(material), material);

  const layers = {} as Record<Region, Layer>;
  const outlines = {} as Record<Region, MeshBasicMaterial>;
  const strokes = {} as Record<Region, LineBasicMaterial>;
  for (const region of ["cup", "mic", "rest"] as const) {
    const mask = keep(new MeshBasicMaterial({ colorWrite: false, polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1, visible: false }));
    strokes[region] = keep(new LineBasicMaterial({ color: LINE_COLOUR, transparent: true, depthWrite: false, toneMapped: false, visible: false }));
    outlines[region] = keep(outlineMaterial());
    const lines = [
      { material: strokes[region] as Material, opacity: OPACITY.crease },
      { material: outlines[region] as Material, opacity: OPACITY.outline },
    ];
    layers[region] = { solid: 1, surfaces: new Map(), lines, mask };
  }

  const part = (name: string): Object3D => {
    const node = model.getObjectByName(name);
    if (!node) throw new Error(`the headset model has no ${name}`);
    return node;
  };
  const regions = new Map<Object3D, Region>();
  part("cup_R").traverse((object) => regions.set(object, "cup"));
  part("mic").traverse((object) => regions.set(object, "mic"));

  const meshes: Mesh[] = [];
  model.traverse((object) => {
    if (object instanceof Mesh) meshes.push(object);
  });
  for (const mesh of meshes) {
    const region = regions.get(mesh) ?? "rest";
    const layer = layers[region];
    const geometry = mesh.geometry as BufferGeometry;

    const original = mesh.material as Material;
    let surface = layer.surfaces.get(original);
    if (!surface) {
      surface = keep(original.clone());
      layer.surfaces.set(original, surface);
    }
    mesh.material = surface;
    mesh.userData.solid = true;

    const mask = new Mesh(geometry, layer.mask);
    // After the solid surfaces, so a hidden part never punches a hole in a solid one behind it.
    mask.renderOrder = 1;

    const creases = new EdgesGeometry(geometry, CREASE_DEGREES);
    geometries.push(creases);
    const stroke = new LineSegments(creases, strokes[region]);
    const rim = new Mesh(geometry, outlines[region]);
    // Over the fading surfaces, always. Left to sorting by distance, the order, and so the blend,
    // would change with the shape of each part.
    stroke.renderOrder = rim.renderOrder = 2;
    mesh.add(mask, stroke, rim);
  }

  return {
    update(seconds, view, instant) {
      let moving = false;
      for (const region of ["cup", "mic", "rest"] as const) {
        const layer = layers[region];
        const goal = SOLID[view][region];
        layer.solid = approach(layer.solid, goal, seconds, instant ? 1000 : RATE);
        if (layer.solid !== goal) moving = true;

        const fading = layer.solid < 1;
        for (const surface of layer.surfaces.values()) {
          surface.visible = layer.solid > 0;
          surface.opacity = layer.solid;
          // A surface blends only while it is on its way; fully solid it draws as before.
          if (surface.transparent !== fading) {
            surface.transparent = fading;
            surface.needsUpdate = true;
          }
        }
        for (const { material, opacity } of layer.lines) {
          material.visible = fading;
          material.opacity = opacity * (1 - layer.solid);
        }
        layer.mask.visible = fading;
      }
      return moving;
    },
    materials(name) {
      return Object.values(layers).flatMap((layer) => [...layer.surfaces.values()].filter((material) => material.name === name));
    },
    dispose() {
      for (const geometry of geometries) geometry.dispose();
      for (const material of made) material.dispose();
    },
  };
}
