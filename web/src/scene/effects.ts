/**
 * One subtle shape of light per feature, around the ear cups or the mic. They show only in the
 * menu they belong to: opening it draws them out, leaving it draws them in. A switch turned on
 * there arrives with a small burst, and one turned off fades away.
 */

import { BufferGeometry, Float32BufferAttribute, Group, Mesh, MeshBasicMaterial, Points, PointsMaterial, TorusGeometry, type Material, type Object3D, type Vector3 } from "three";
import type { Effect } from "./effects-map";
import { approach, type View } from "./motion";

export interface Effects {
  set(active: readonly Effect[]): void;
  /** Advances fades by `seconds` and motion to `time`. True while something is still fading. */
  update(seconds: number, time: number, view: View, instant: boolean): boolean;
  /** True if anything is on screen that could move. */
  showing(): boolean;
  dispose(): void;
}

interface Rig {
  groups: Group[];
  materials: { material: Material; opacity: number }[];
  animate(time: number): void;
  presence: number;
  burst: number;
  on: boolean;
}

/** Where an effect sits. The wearer's right cup is the one the camera goes to for sound. */
type Place = "near" | "far" | "mic";

const SHOWN: Record<View, Record<Place, number>> = {
  home: { near: 0, far: 0, mic: 0 },
  headset: { near: 0, far: 0, mic: 0 },
  sound: { near: 1, far: 0, mic: 0 },
  mic: { near: 0, far: 0, mic: 1 },
};

/** How much the shapes grow to clear the cups and the mic foam. */
const CUP_FIT = 1.15;
const MIC_FIT = 1.3;

/** Where the model's cups and mic are: the wearer's right cup, the left one, and the mic foam. */
export interface Places {
  cupNear: Vector3;
  cupFar: Vector3;
  micCentre: Vector3;
}

export function buildEffects(root: Group, at: Places, accent: number): Effects {
  const geometries: BufferGeometry[] = [];
  const all: Material[] = [];
  const keep = <T extends BufferGeometry>(geometry: T): T => (geometries.push(geometry), geometry);

  const glow = (opacity: number) => {
    const material = new MeshBasicMaterial({ color: accent, transparent: true, opacity: 0, depthWrite: false });
    all.push(material);
    return { material, opacity };
  };
  const dots = (positions: number[], size: number, opacity: number) => {
    const geometry = keep(new BufferGeometry());
    geometry.setAttribute("position", new Float32BufferAttribute(positions, 3));
    const material = new PointsMaterial({ color: accent, size, transparent: true, opacity: 0, depthWrite: false });
    all.push(material);
    return { object: new Points(geometry, material), entry: { material, opacity } };
  };
  const arc = (radius: number, tube: number, angle: number, material: Material) => new Mesh(keep(new TorusGeometry(radius, tube, 8, 96, angle)), material);

  /** A group at each ear cup, with +x pointing away from the head. */
  const cups = () =>
    [-1, 1].map((side) => {
      const group = new Group();
      group.position.copy(side < 0 ? at.cupNear : at.cupFar);
      group.position.x += side * 0.08;
      group.scale.x = side;
      group.userData.place = side < 0 ? "near" : "far";
      group.userData.side = side;
      group.userData.fit = CUP_FIT;
      root.add(group);
      return group;
    });
  const atMic = () => {
    const group = new Group();
    group.position.copy(at.micCentre);
    group.userData.place = "mic";
    group.userData.side = 1;
    group.userData.fit = MIC_FIT;
    root.add(group);
    return group;
  };
  const circle = (count: number, radius: number) =>
    Array.from({ length: count }, (_, i) => (i / count) * Math.PI * 2).flatMap((a) => [0, Math.cos(a) * radius, Math.sin(a) * radius]);

  const rig = (groups: Group[], materials: Rig["materials"], animate: Rig["animate"]): Rig => ({ groups, materials, animate, presence: 0, burst: 0, on: false });

  /** Two orbits crossing round each cup: sound from all around. */
  function spatial(): Rig {
    const material = glow(0.5);
    const spinners: Object3D[] = [];
    const groups = cups();
    for (const group of groups) {
      for (const tilt of [0.55, -0.55]) {
        const orbit = new Group();
        orbit.rotation.z = tilt;
        const ring = arc(0.56, 0.005, Math.PI * 1.1, material.material);
        ring.rotation.y = Math.PI / 2;
        const spinner = new Group();
        spinner.add(ring);
        orbit.add(spinner);
        group.add(orbit);
        spinners.push(spinner);
      }
    }
    return rig(groups, [material], (time) => spinners.forEach((s, i) => (s.rotation.x = time * (i % 2 ? -0.9 : 0.9) + i)));
  }

  /** A heavy ring that breathes slowly behind each cup: low end. */
  function bass(): Rig {
    const material = glow(0.3);
    const rings: Mesh[] = [];
    const groups = cups();
    for (const group of groups) {
      const ring = arc(0.47, 0.024, Math.PI * 2, material.material);
      ring.rotation.y = Math.PI / 2;
      ring.position.x = -0.04;
      group.add(ring);
      rings.push(ring);
    }
    return rig(groups, [material], (time) => rings.forEach((r) => r.scale.setScalar(1 + 0.055 * Math.sin(time * 3.2))));
  }

  /** An even circle of dots: everything at one level. */
  function level(): Rig {
    const groups = cups();
    const made = groups.map((group) => {
      const set = dots(circle(30, 0.56), 0.03, 0.9);
      set.object.position.x = 0.16;
      group.add(set.object);
      return set;
    });
    return rig(groups, made.map((m) => m.entry), (time) => made.forEach((m) => (m.object.rotation.x = time * 0.25)));
  }

  /** Short arcs stepping out from each cup: a voice coming forward. */
  function clarity(): Rig {
    const materials = [glow(0.8), glow(0.6), glow(0.4)];
    const groups = cups();
    for (const group of groups) {
      materials.forEach((m, i) => {
        const ring = arc(0.12 + i * 0.1, 0.007, Math.PI * 0.7, m.material);
        ring.rotation.set(0, Math.PI / 2, -Math.PI * 0.35);
        ring.position.x = 0.32 + i * 0.08;
        group.add(ring);
      });
    }
    return rig(groups, materials, (time) =>
      groups.forEach((g) => g.children.forEach((child, i) => child.scale.setScalar(1 + 0.08 * Math.sin(time * 3 - i * 1.1)))),
    );
  }

  /** Arcs rising from the mic: your voice, made clearer. */
  function voice(): Rig {
    const materials = [glow(0.8), glow(0.55), glow(0.3)];
    const group = atMic();
    materials.forEach((m, i) => {
      const ring = arc(0.17 + i * 0.09, 0.006, Math.PI * 0.6, m.material);
      ring.rotation.z = Math.PI * 0.7;
      group.add(ring);
    });
    return rig([group], materials, (time) => group.children.forEach((c, i) => c.scale.setScalar(1 + 0.07 * Math.sin(time * 3 - i))));
  }

  /** A shell of dots round the mic, keeping noise out. */
  function noise(): Rig {
    const positions: number[] = [];
    const count = 110;
    for (let i = 0; i < count; i++) {
      const y = 1 - (2 * (i + 0.5)) / count;
      const r = Math.sqrt(1 - y * y);
      const a = i * 2.399963;
      positions.push(Math.cos(a) * r * 0.25, y * 0.25, Math.sin(a) * r * 0.25);
    }
    const group = atMic();
    const set = dots(positions, 0.02, 0.9);
    group.add(set.object);
    return rig([group], [set.entry], (time) => set.object.rotation.set(time * 0.2, time * 0.45, 0));
  }

  /** Two hoops, ahead of and behind the foam, across the boom: a gate. */
  function gate(): Rig {
    const material = glow(0.8);
    const group = atMic();
    for (const offset of [-0.17, 0.17]) {
      const ring = arc(0.17, 0.007, Math.PI * 2, material.material);
      ring.position.z = offset;
      group.add(ring);
    }
    return rig([group], [material], (time) => group.children.forEach((c, i) => (c.position.z = (i ? 1 : -1) * (0.17 + 0.02 * Math.sin(time * 2.6)))));
  }

  function micLevel(): Rig {
    const group = atMic();
    const set = dots(circle(22, 0.33), 0.026, 0.8);
    // Stood across the boom, which points forward, and turned about it.
    set.object.rotation.y = Math.PI / 2;
    const spinner = new Group();
    spinner.add(set.object);
    group.add(spinner);
    return rig([group], [set.entry], (time) => (spinner.rotation.z = -time * 0.3));
  }

  const rigs: Record<Effect, Rig> = { spatial: spatial(), bass: bass(), level: level(), clarity: clarity(), voice: voice(), noise: noise(), gate: gate(), micLevel: micLevel() };
  const list = Object.values(rigs);
  for (const r of list) for (const g of r.groups) g.visible = false;

  const room: Record<Place, number> = { ...SHOWN.home };

  return {
    set(active) {
      for (const [name, r] of Object.entries(rigs) as [Effect, Rig][]) {
        const on = active.includes(name);
        if (on && !r.on) r.burst = 1;
        r.on = on;
      }
    },
    update(seconds, time, view, instant) {
      let moving = false;
      for (const place of ["near", "far", "mic"] as const) {
        room[place] = approach(room[place], SHOWN[view][place], seconds, instant ? 1000 : 5);
        if (room[place] !== SHOWN[view][place]) moving = true;
      }
      for (const r of list) {
        r.presence = approach(r.presence, r.on ? 1 : 0, seconds, instant ? 1000 : 6);
        r.burst = approach(r.burst, 0, seconds, instant ? 1000 : 3.5);
        if (r.presence !== (r.on ? 1 : 0) || r.burst !== 0) moving = true;
        for (const group of r.groups) {
          const place = group.userData.place as Place;
          group.visible = r.presence > 0 && room[place] > 0;
          // The burst: starts a little large and settles into place.
          const size = (1 + r.burst * 0.35) * room[place] * (group.userData.fit as number);
          // The side is kept apart: a group drawn in to nothing has no sign left to read it from.
          group.scale.set((group.userData.side as number) * size, size, size);
        }
        for (const { material, opacity } of r.materials) material.opacity = opacity * r.presence;
        if (r.presence > 0) r.animate(time);
      }
      return moving;
    },
    showing: () => list.some((r) => r.on && r.groups.some((group) => group.visible)),
    dispose() {
      for (const geometry of geometries) geometry.dispose();
      for (const material of all) material.dispose();
    },
  };
}
