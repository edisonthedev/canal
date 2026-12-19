// Writes the model the site ships: the full model without the triangles no camera in the app can
// ever show, and with its surface directions in one byte per axis (KHR_mesh_quantization), finer
// than the shading on screen can tell. Run it after changing the model or the camera views:
// pnpm run trim
import { readFileSync, writeFileSync } from "node:fs";
import { availableParallelism } from "node:os";
import { fileURLToPath } from "node:url";
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import { DISTANCES, draw, grid, poses, primitives, readGlb, sharedEdges } from "./model-visibility.mjs";

const FULL = fileURLToPath(new URL("../model/headset.full.glb", import.meta.url));
const SHIPPED = fileURLToPath(new URL("../src/assets/headset.glb", import.meta.url));
/** Picture size for looking: finer than a sharp screen shows the headset. */
const SIZE = 2000;
/** Rows of neighbouring triangles kept beyond what was seen, for looks between the ones taken. */
const MARGIN = 1;

const full = readFileSync(FULL);
const glb = readGlb(full);
const prims = primitives(glb);
const total = prims.reduce((sum, p) => sum + p.index.length / 3, 0);
const edges = sharedEdges(prims);
const cameras = poses(grid(5)).flatMap((pose) => DISTANCES.map((scale) => [pose, scale]));

if (isMainThread) await trim();
else parentPort.postMessage(look(workerData.first, workerData.step));

/** Looks from every camera in one worker's share. */
function look(first, step) {
  const marks = { seen: new Uint8Array(total), edges, shows: new Uint8Array(edges.length) };
  for (let i = first; i < cameras.length; i += step) draw(prims, ...cameras[i], SIZE, marks);
  return { seen: marks.seen, shows: marks.shows };
}

/** Which triangles can be drawn, and which edges could show, from all cameras together. */
async function lookFromEverywhere() {
  // Leave the machine usable: at most six cores, and never all of them.
  const step = Math.max(1, Math.min(6, availableParallelism() - 2));
  const shares = await Promise.all(
    Array.from({ length: step }, (_, first) => new Promise((resolve, reject) => {
      new Worker(new URL(import.meta.url), { workerData: { first, step } }).once("message", resolve).once("error", reject);
    })),
  );
  const seen = new Uint8Array(total);
  const shows = new Uint8Array(edges.length);
  for (const share of shares) {
    share.seen.forEach((v, i) => v && (seen[i] = 1));
    share.shows.forEach((v, i) => v && (shows[i] = 1));
  }
  return { seen, shows };
}

/** Adds the margin, then closes up wherever cutting would change the lines the menus draw. */
function choose({ seen, shows }) {
  const keep = seen.slice();
  let base = 0;
  for (const prim of prims) {
    const count = prim.index.length / 3;
    // Vertices split for shading still touch: join them by position.
    const ids = new Map();
    const welded = Array.from({ length: prim.local.length / 3 }, (_, v) => {
      const key = [0, 1, 2].map((axis) => Math.round(prim.local[v * 3 + axis] * 1e4)).join(",");
      if (!ids.has(key)) ids.set(key, ids.size);
      return ids.get(key);
    });
    const own = keep.subarray(base, (base += count));
    for (let ring = 0; ring < MARGIN; ring++) {
      const touched = new Set();
      for (let t = 0; t < count; t++) if (own[t]) for (let k = 0; k < 3; k++) touched.add(welded[prim.index[3 * t + k]]);
      for (let t = 0; t < count; t++) if (!own[t] && [0, 1, 2].some((k) => touched.has(welded[prim.index[3 * t + k]]))) own[t] = 1;
    }
  }
  // Where an edge could show: a crease needs one of its triangles to stay, and a smooth edge needs
  // both or neither, or the cut would be drawn as a new outline. Repeat until that holds everywhere.
  for (let changed = true; changed; ) {
    changed = false;
    edges.forEach(({ one, two, smooth }, e) => {
      if (!shows[e] || (smooth ? keep[one] === keep[two] : keep[one] || keep[two])) return;
      keep[one] = keep[two] = 1;
      changed = true;
    });
  }
  return keep;
}

/** The model with only the triangles marked in `keep`, as a binary glTF file. */
function write(keep) {
  const views = [];
  const accessors = [];
  const chunks = [];
  let length = 0;
  const add = (array, type, target, extra = {}, stride = 0) => {
    const bytes = Buffer.from(array.buffer, array.byteOffset, array.byteLength);
    views.push({ buffer: 0, byteOffset: length, byteLength: bytes.length, target, ...(stride && { byteStride: stride }) });
    const componentType = array instanceof Float32Array ? 5126 : array instanceof Int8Array ? 5120 : array instanceof Uint16Array ? 5123 : 5125;
    const width = type !== "VEC3" ? 1 : stride ? stride / array.BYTES_PER_ELEMENT : 3;
    accessors.push({ bufferView: views.length - 1, componentType, count: array.length / width, type, ...extra });
    const padding = (4 - (bytes.length % 4)) % 4;
    chunks.push(bytes, Buffer.alloc(padding));
    length += bytes.length + padding;
    return accessors.length - 1;
  };

  const meshes = glb.json.meshes.map((mesh) => ({ ...mesh, primitives: [] }));
  let base = 0;
  for (const prim of prims) {
    const own = keep.subarray(base, (base += prim.index.length / 3));
    const moved = new Map();
    const place = (v) => moved.get(v) ?? moved.set(v, moved.size).get(v);
    const index = [];
    own.forEach((kept, t) => kept && index.push(...[0, 1, 2].map((k) => place(prim.index[3 * t + k]))));
    if (!index.length) continue;
    // Keep the outermost vertices even where no triangle uses them now, so the part's bounds do not
    // move: the renderer and the effects both go by them.
    for (let axis = 0; axis < 3; axis++) {
      for (const sign of [1, -1]) {
        let edge = 0;
        for (let v = 1; v < prim.local.length / 3; v++) if (sign * prim.local[v * 3 + axis] > sign * prim.local[edge * 3 + axis]) edge = v;
        place(edge);
      }
    }
    const position = new Float32Array(moved.size * 3);
    // Three bytes and one of padding: vertex data must start on a multiple of four.
    const normal = new Int8Array(moved.size * 4);
    for (const [from, to] of moved) {
      position.set(prim.local.subarray(from * 3, from * 3 + 3), to * 3);
      for (let axis = 0; axis < 3; axis++) normal[to * 4 + axis] = Math.round(prim.normal[from * 3 + axis] * 127);
    }
    const bound = (pick) => [0, 1, 2].map((axis) => pick(...position.filter((_, i) => i % 3 === axis)));
    meshes[prim.mesh].primitives.push({
      ...glb.json.meshes[prim.mesh].primitives[prim.part],
      attributes: {
        POSITION: add(position, "VEC3", 34962, { min: bound(Math.min), max: bound(Math.max) }),
        NORMAL: add(normal, "VEC3", 34962, { normalized: true }, 4),
      },
      indices: add(moved.size > 65535 ? Uint32Array.from(index) : Uint16Array.from(index), "SCALAR", 34963),
    });
  }

  // A mesh with nothing left goes; its node stays, since names and positions are still used.
  const renumber = new Map();
  const remaining = meshes.filter((mesh, i) => mesh.primitives.length && renumber.set(i, renumber.size));
  const nodes = glb.json.nodes.map(({ mesh, ...node }) => (renumber.has(mesh) ? { ...node, mesh: renumber.get(mesh) } : node));

  const quantized = ["KHR_mesh_quantization"];
  const json = { ...glb.json, extensionsUsed: quantized, extensionsRequired: quantized, nodes, meshes: remaining, accessors, bufferViews: views, buffers: [{ byteLength: length }] };
  const text = Buffer.from(JSON.stringify(json));
  const chunk = (data, kind) => {
    const header = Buffer.alloc(8);
    header.writeUInt32LE(data.length, 0);
    header.write(kind, 4, "latin1");
    return Buffer.concat([header, data]);
  };
  const body = Buffer.concat([
    chunk(Buffer.concat([text, Buffer.alloc((4 - (text.length % 4)) % 4, 0x20)]), "JSON"),
    chunk(Buffer.concat(chunks), "BIN\0"),
  ]);
  const head = Buffer.alloc(12);
  head.write("glTF", 0);
  head.writeUInt32LE(2, 4);
  head.writeUInt32LE(12 + body.length, 8);
  return Buffer.concat([head, body]);
}

async function trim() {
  const looked = await lookFromEverywhere();
  const keep = choose(looked);
  const out = write(keep);
  writeFileSync(SHIPPED, out);

  const count = (marks) => marks.reduce((sum, v) => sum + v, 0);
  console.log(`looked from ${cameras.length} cameras: ${count(looked.seen)} of ${total} triangles can be drawn`);
  console.log(`kept ${count(keep)} so that no cut shows (${Math.round((1 - count(keep) / total) * 100)}% fewer), ${(full.length / 1024).toFixed(0)} KB -> ${(out.length / 1024).toFixed(0)} KB`);
}
