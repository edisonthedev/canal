/**
 * The headset, built from primitives. There is no downloaded model and no texture, so it costs a
 * few kilobytes of code and nothing to fetch. It is a plain likeness with no logos.
 *
 * Roughly two units tall, centred on the origin, facing +z. The wearer's left (with the mic) is +x.
 */

import {
  CapsuleGeometry,
  CatmullRomCurve3,
  CircleGeometry,
  CylinderGeometry,
  DoubleSide,
  Group,
  LatheGeometry,
  Mesh,
  MeshBasicMaterial,
  MeshStandardMaterial,
  SphereGeometry,
  TorusGeometry,
  TubeGeometry,
  Vector2,
  Vector3,
  type BufferGeometry,
  type Material,
} from "three";

export const ACCENT = 0x5fd08a;
export const DANGER = 0xff5a4e;

export interface HeadsetModel {
  root: Group;
  /** The thin rings on the ear cups. */
  cupLight: MeshStandardMaterial;
  /** The ring behind the mic foam. */
  micLight: MeshStandardMaterial;
  /** Sound rings that leave the cups, one material shared. */
  pulses: Mesh[];
  pulseMaterial: MeshBasicMaterial;
  dispose(): void;
}

const curve = (points: [number, number, number][]) => new CatmullRomCurve3(points.map(([x, y, z]) => new Vector3(x, y, z)));

/** A flat strap following a curve drawn in the x-y plane: a tube, widened front to back. */
function strap(path: CatmullRomCurve3, width: number, thickness: number): TubeGeometry {
  return new TubeGeometry(path, 96, thickness / 2, 24).scale(1, 1, width / thickness) as TubeGeometry;
}

export function buildHeadset(): HeadsetModel {
  const shell = new MeshStandardMaterial({ color: 0x3b4048, roughness: 0.44, metalness: 0.3 });
  const soft = new MeshStandardMaterial({ color: 0x262a30, roughness: 0.92, metalness: 0 });
  const metal = new MeshStandardMaterial({ color: 0x6b737d, roughness: 0.3, metalness: 0.65 });
  const plate = new MeshStandardMaterial({ color: 0x2a2e35, roughness: 0.26, metalness: 0.45 });
  const cupLight = new MeshStandardMaterial({ color: 0x0c0d0f, emissive: ACCENT, emissiveIntensity: 0.15, roughness: 0.4 });
  const micLight = new MeshStandardMaterial({ color: 0x0c0d0f, emissive: ACCENT, emissiveIntensity: 0.15, roughness: 0.4 });
  const pulseMaterial = new MeshBasicMaterial({ color: ACCENT, transparent: true, opacity: 0, depthWrite: false, side: DoubleSide });

  const root = new Group();
  const geometries: BufferGeometry[] = [];
  const add = (parent: Group, geometry: BufferGeometry, material: Material): Mesh => {
    geometries.push(geometry);
    const mesh = new Mesh(geometry, material);
    parent.add(mesh);
    return mesh;
  };

  // Headband, with its cushion underneath the top. Each strap gets rounded ends.
  const band = (points: [number, number, number][], width: number, thickness: number, material: Material) => {
    const path = curve(points);
    add(root, strap(path, width, thickness), material);
    for (const at of [0, 1]) {
      const cap = add(root, new SphereGeometry(thickness / 2, 24, 16).scale(1, 1, width / thickness), material);
      cap.position.copy(path.getPoint(at));
    }
  };
  band([[-0.86, 0.02, 0], [-0.9, 0.44, 0], [-0.66, 0.87, 0], [0, 1.07, 0], [0.66, 0.87, 0], [0.9, 0.44, 0], [0.86, 0.02, 0]], 0.25, 0.08, shell);
  band([[-0.62, 0.79, 0], [-0.34, 0.92, 0], [0, 0.97, 0], [0.34, 0.92, 0], [0.62, 0.79, 0]], 0.21, 0.1, soft);

  const pulses: Mesh[] = [];
  for (const side of [-1, 1]) {
    // The arm from the band down to the cup.
    add(root, new TubeGeometry(curve([[side * 0.865, 0.14, 0], [side * 0.92, -0.06, 0], [side * 1.04, -0.24, 0], [side * 1.09, -0.42, 0]]), 24, 0.042, 12), metal);
    const pivot = add(root, new CylinderGeometry(0.085, 0.085, 0.07, 24), metal);
    pivot.position.set(side * 1.09, -0.45, 0);
    pivot.rotation.z = Math.PI / 2;

    // The ear cup, drawn lying outward along +x and mirrored for the other side.
    const cup = new Group();
    cup.position.set(side * 0.84, -0.45, 0);
    cup.rotation.z = side * 0.07;
    cup.scale.set(side, 1.22, 1);
    root.add(cup);

    const profile = [[0, 0], [0.3, 0], [0.37, 0.025], [0.395, 0.09], [0.385, 0.165], [0.345, 0.215], [0.27, 0.23], [0, 0.23]].map(([r, h]) => new Vector2(r, h));
    add(cup, new LatheGeometry(profile, 56), shell).rotation.z = -Math.PI / 2;
    const face = add(cup, new CylinderGeometry(0.265, 0.265, 0.022, 48), plate);
    face.position.x = 0.232;
    face.rotation.z = Math.PI / 2;
    const ring = add(cup, new TorusGeometry(0.19, 0.011, 10, 64), cupLight);
    ring.position.x = 0.248;
    ring.rotation.y = Math.PI / 2;

    const cushion = add(cup, new TorusGeometry(0.262, 0.108, 24, 56), soft);
    cushion.position.x = -0.055;
    cushion.rotation.y = Math.PI / 2;
    const driver = add(cup, new CircleGeometry(0.19, 40), plate);
    driver.position.x = -0.008;
    driver.rotation.y = -Math.PI / 2;

    const pulse = add(cup, new TorusGeometry(0.34, 0.007, 8, 72), pulseMaterial);
    pulse.position.x = 0.27;
    pulse.rotation.y = Math.PI / 2;
    pulse.visible = false;
    pulses.push(pulse);
  }

  // The mic boom, from the left cup round to the mouth.
  const boom = curve([[0.97, -0.72, 0.1], [0.98, -0.93, 0.36], [0.78, -1.03, 0.68], [0.47, -1.0, 0.84]]);
  add(root, new TubeGeometry(boom, 48, 0.024, 10), metal);
  const socket = add(root, new CylinderGeometry(0.052, 0.052, 0.1, 20), shell);
  socket.position.copy(boom.getPoint(0.02));
  socket.rotation.x = -0.7;

  const end = boom.getPoint(1);
  const along = boom.getTangent(1);
  const tip = new Group();
  tip.position.copy(end);
  tip.quaternion.setFromUnitVectors(new Vector3(0, 1, 0), along);
  root.add(tip);
  add(tip, new CapsuleGeometry(0.072, 0.12, 8, 24), soft).position.y = 0.11;
  const collar = add(tip, new TorusGeometry(0.052, 0.012, 10, 32), micLight);
  collar.position.y = 0.005;
  collar.rotation.x = Math.PI / 2;

  return {
    root,
    cupLight,
    micLight,
    pulses,
    pulseMaterial,
    dispose() {
      for (const geometry of geometries) geometry.dispose();
      for (const material of [shell, soft, metal, plate, cupLight, micLight, pulseMaterial]) material.dispose();
    },
  };
}
