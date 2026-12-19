// What of the headset model can ever be drawn. A small software renderer looks at the model from
// every camera the app can reach, so the trimming tool can drop the rest and the test can show
// that nothing on screen changed. Plain Node, no dependencies.
import { VIEWS } from "../src/scene/motion.ts";

/** How far the outline stands out from the surface: the same figure as `scene/focus.ts`. */
const OUTLINE = 0.006;
/** How far the first appearance starts from home: the same figures as `scene/stage.ts`. */
const SWING = { yaw: -0.9, distance: 1.8 };
/** A narrow screen with a panel up puts the camera up to this many times further back. */
export const DISTANCES = [1, 1.6, 3.6];
const KEYS = ["yaw", "pitch", "distance", "x", "y", "z"];
/**
 * In a menu the app writes its hidden depth a little further back (`polygonOffset` in
 * `scene/focus.ts`): by the surface's slope from one pixel to the next. Whatever is that close
 * behind can show. Twice the slope covers screens with pixels twice the size of these.
 */
const SLOPE = 2;
/**
 * Screens smooth edges by sampling within pixels, so a triangle counts as seen when it comes this
 * close to a pixel's middle, in pixels.
 */
const REACH = 0.75;

/** Edges flatter than this are not drawn as outlines while both their triangles are there. */
const CREASE_DEGREES = 25;

const BYTE = 5120;
const FLOAT = 5126;
const UNSIGNED_SHORT = 5123;
const UNSIGNED_INT = 5125;

export function readGlb(buffer) {
  if (buffer.toString("ascii", 0, 4) !== "glTF") throw new Error("not a binary glTF file");
  const jsonLength = buffer.readUInt32LE(12);
  const json = JSON.parse(buffer.toString("utf8", 20, 20 + jsonLength));
  const bin = buffer.subarray(20 + jsonLength + 8);
  return { json, bin };
}

function read(glb, index) {
  const accessor = glb.json.accessors[index];
  const view = glb.json.bufferViews[accessor.bufferView];
  // The shipped model's normals: a byte per axis, -127 to 127 standing for -1 to 1.
  if (accessor.componentType === BYTE && accessor.normalized && accessor.type === "VEC3") {
    const at = glb.bin.byteOffset + (view.byteOffset ?? 0) + (accessor.byteOffset ?? 0);
    const stride = view.byteStride ?? 3;
    const raw = new Int8Array(glb.bin.buffer, at, accessor.count * stride);
    return Float32Array.from({ length: accessor.count * 3 }, (_, i) => Math.max(raw[Math.floor(i / 3) * stride + (i % 3)] / 127, -1));
  }
  if (view.byteStride && view.byteStride !== (accessor.type === "VEC3" ? 12 : 0)) throw new Error("interleaved data is not supported");
  const width = accessor.type === "VEC3" ? 3 : 1;
  const Type = accessor.componentType === FLOAT ? Float32Array : accessor.componentType === UNSIGNED_SHORT ? Uint16Array : accessor.componentType === UNSIGNED_INT ? Uint32Array : null;
  if (!Type) throw new Error(`unsupported component type ${accessor.componentType}`);
  const start = (view.byteOffset ?? 0) + (accessor.byteOffset ?? 0);
  const bytes = glb.bin.subarray(start, start + accessor.count * width * Type.BYTES_PER_ELEMENT);
  return new Type(Uint8Array.from(bytes).buffer);
}

/** The parts that stay solid in a menu while the rest turns to lines: as in `scene/focus.ts`. */
const SOLO = { cup_R: "cup", mic: "mic" };

/** Every primitive of the model, with its triangles placed where the nodes put them. */
export function primitives(glb) {
  const found = [];
  const walk = (index, at, within) => {
    const node = glb.json.nodes[index];
    const region = SOLO[node.name] ?? within;
    if (node.matrix || node.rotation || node.scale) throw new Error(`${node.name}: only moved nodes are supported`);
    const here = (node.translation ?? [0, 0, 0]).map((value, axis) => value + at[axis]);
    if (node.mesh !== undefined) {
      glb.json.meshes[node.mesh].primitives.forEach((primitive, part) => {
        const extra = Object.keys(primitive.attributes).filter((name) => name !== "POSITION" && name !== "NORMAL");
        if (extra.length || primitive.indices === undefined) throw new Error(`${node.name}: expected indexed positions and normals only`);
        const local = read(glb, primitive.attributes.POSITION);
        found.push({
          name: node.name,
          region,
          mesh: node.mesh,
          part,
          offset: here,
          local,
          world: Float64Array.from(local, (value, i) => value + here[i % 3]),
          normal: read(glb, primitive.attributes.NORMAL),
          index: read(glb, primitive.indices),
        });
      });
    }
    for (const child of node.children ?? []) walk(child, here, region);
  };
  for (const root of glb.json.scenes[glb.json.scene ?? 0].nodes) walk(root, [0, 0, 0], "rest");
  return found;
}

/**
 * Camera poses the app can be in. It moves between its views in straight lines through pose
 * space, and a move can be interrupted by another, so any blend of the views (and of the swing
 * it opens with) is reachable. `weights` chooses the blends.
 */
export function poses(weights) {
  const corners = [...Object.values(VIEWS), { ...VIEWS.home, yaw: VIEWS.home.yaw + SWING.yaw, distance: VIEWS.home.distance + SWING.distance }];
  return weights(corners.length).map((w) => Object.fromEntries(KEYS.map((key) => [key, w.reduce((sum, share, i) => sum + share * corners[i][key], 0)])));
}

/** All blends of `count` corners in steps of 1/`steps`. */
export const grid = (steps) => (count) => {
  const all = [];
  const fill = (left, prefix) => {
    if (prefix.length === count - 1) return all.push([...prefix, left].map((n) => n / steps));
    for (let i = 0; i <= left; i++) fill(left - i, [...prefix, i]);
  };
  fill(steps, []);
  return all;
};

/**
 * Every edge between two triangles, and whether the surface runs smoothly over it. A crease is
 * drawn as a line, which goes if both triangles go. A smooth edge is not, but becomes one if just
 * one of the two goes, as `EdgesGeometry` draws any edge that has a single triangle.
 */
export function sharedEdges(prims) {
  const found = [];
  const limit = Math.cos((CREASE_DEGREES * Math.PI) / 180) - 0.02;
  let base = 0;
  prims.forEach((prim, p) => {
    const at = (v) => prim.local.subarray(v * 3, v * 3 + 3);
    const key = (v) => [...at(v)].map((n) => Math.round(n * 1e4)).join(",");
    const open = new Map();
    for (let t = 0; t < prim.index.length / 3; t++) {
      const corner = [0, 1, 2].map((k) => prim.index[3 * t + k]);
      const [a, b, c] = corner.map(at);
      const u = [0, 1, 2].map((i) => b[i] - a[i]), v = [0, 1, 2].map((i) => c[i] - a[i]);
      const n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
      const length = Math.hypot(...n) || 1;
      const normal = n.map((x) => x / length);
      for (let k = 0; k < 3; k++) {
        const from = corner[k], to = corner[(k + 1) % 3];
        const name = [key(from), key(to)].sort().join("|");
        const other = open.get(name);
        if (!other) open.set(name, { p, from, to, id: base + t, normal });
        else {
          open.delete(name);
          const smooth = normal.reduce((sum, x, i) => sum + x * other.normal[i], 0) >= limit;
          found.push({ p, from: other.from, to: other.to, one: other.id, two: base + t, smooth });
        }
      }
    }
    base += prim.index.length / 3;
  });
  return found;
}

/**
 * Draws the model from one pose. `front` holds the nearness of the closest surface at each pixel,
 * `solo` the same for each menu's solid part taken alone, since it shows through the lines around
 * it, and `rim` that of the outline shell where it shows. With `marks`, every triangle that could
 * reach the screen is marked in `marks.seen`, and every edge that would show if it were a line in
 * `marks.shows`.
 */
export function draw(prims, pose, scale, size, marks) {
  const seen = marks?.seen;
  const cy = Math.cos(pose.yaw), sy = Math.sin(pose.yaw), cp = Math.cos(pose.pitch), sp = Math.sin(pose.pitch);
  // Turn about y by the yaw, then about x by the pitch.
  const turn = (x, y, z) => {
    const x1 = cy * x + sy * z, z1 = -sy * x + cy * z;
    return [x1, cp * y - sp * z1, sp * y + cp * z1];
  };
  const target = turn(pose.x, pose.y, pose.z);
  const distance = pose.distance * scale;
  const camera = [target[0], target[1], target[2] + distance];
  // Zoomed so the model fills the picture at any distance; the lines of sight are what matter.
  const focal = ((size / 2) * distance) / 1.75;

  const project = (points) => {
    const out = new Float64Array(points.length);
    for (let i = 0; i < points.length; i += 3) {
      const [x, y, z] = turn(points[i], points[i + 1], points[i + 2]);
      const nearness = 1 / (camera[2] - z);
      out[i] = size / 2 + (x - camera[0]) * nearness * focal;
      out[i + 1] = size / 2 - (y - camera[1]) * nearness * focal;
      out[i + 2] = nearness;
    }
    return out;
  };

  const rim = new Float64Array(size * size);
  const projected = prims.map((p) => project(p.world));
  const swollen = prims.map((p) => project(p.world.map((value, i) => value + p.normal[i] * OUTLINE)));

  const raster = (points, a, b, c, backwards, plot, reach = 0) => {
    const ax = points[a], ay = points[a + 1], bx = points[b], by = points[b + 1], cx = points[c], cy2 = points[c + 1];
    const area = (bx - ax) * (cy2 - ay) - (cx - ax) * (by - ay);
    // With y pointing down the picture, a surface facing the camera has a negative area.
    if (backwards ? area <= 0 : area >= 0) return false;
    const na = points[a + 2], nb = points[b + 2] - na, nc = points[c + 2] - na;
    const slope = Math.max(Math.abs(nb * (cy2 - ay) - nc * (by - ay)), Math.abs(nc * (bx - ax) - nb * (cx - ax))) / Math.abs(area);
    const x0 = Math.max(0, Math.floor(Math.min(ax, bx, cx) - reach)), x1 = Math.min(size - 1, Math.ceil(Math.max(ax, bx, cx) + reach));
    const y0 = Math.max(0, Math.floor(Math.min(ay, by, cy2) - reach)), y1 = Math.min(size - 1, Math.ceil(Math.max(ay, by, cy2) + reach));
    // `reach` pixels beyond each side, as the shares of the far corner it amounts to.
    const du = (reach * Math.hypot(cx - bx, cy2 - by)) / Math.abs(area);
    const dv = (reach * Math.hypot(ax - cx, ay - cy2)) / Math.abs(area);
    const dw = (reach * Math.hypot(bx - ax, by - ay)) / Math.abs(area);
    const nearest = Math.max(points[a + 2], points[b + 2], points[c + 2]);
    for (let py = y0; py <= y1; py++) {
      for (let px = x0; px <= x1; px++) {
        const sx = px + 0.5, syy = py + 0.5;
        const u = ((bx - sx) * (cy2 - syy) - (cx - sx) * (by - syy)) / area;
        const v = ((cx - sx) * (ay - syy) - (ax - sx) * (cy2 - syy)) / area;
        const w = 1 - u - v;
        if (u < -du || v < -dv || w < -dw) continue;
        const near = Math.min(nearest, u * points[a + 2] + v * points[b + 2] + w * points[c + 2]);
        plot(py * size + px, near, slope, u >= 0 && v >= 0 && w >= 0);
      }
    }
    return true;
  };
  /** True if the middle of the triangle is not behind anything: for slivers that miss every pixel. */
  const clear = (front, points, a, b, c) => {
    const px = Math.floor((points[a] + points[b] + points[c]) / 3), py = Math.floor((points[a + 1] + points[b + 1] + points[c + 1]) / 3);
    if (px < 0 || px >= size || py < 0 || py >= size) return false;
    return (points[a + 2] + points[b + 2] + points[c + 2]) / 3 >= front[py * size + px] * (1 - 1e-4);
  };

  /** Calls `visit` for every triangle of the parts `wanted` picks. */
  const each = (wanted, visit) => {
    let base = 0;
    prims.forEach((prim, p) => {
      const count = prim.index.length / 3;
      for (let t = 0; wanted(prim) && t < count; t++) visit(projected[p], prim.index[3 * t] * 3, prim.index[3 * t + 1] * 3, prim.index[3 * t + 2] * 3, base + t);
      base += count;
    });
  };
  /**
   * The closest surface among the parts `wanted` picks, and the same pushed back as the app's
   * depth mask is. Marks every triangle that is not behind the latter.
   */
  const surface = (wanted) => {
    const depth = new Float64Array(size * size);
    const pushed = seen ? new Float64Array(size * size) : depth;
    each(wanted, (points, a, b, c) => {
      raster(points, a, b, c, false, (i, near, slope) => {
        if (near > depth[i]) depth[i] = near;
        if (seen && near - SLOPE * slope > pushed[i]) pushed[i] = near - SLOPE * slope;
      });
    });
    if (seen) {
      each(wanted, (points, a, b, c, id) => {
        let shows = false;
        const facing = raster(points, a, b, c, false, (i, near) => {
          if (near >= pushed[i] * (1 - 1e-4)) shows = true;
        }, REACH);
        if (facing && (shows || clear(pushed, points, a, b, c))) seen[id] = 1;
      });
    }
    return { depth, pushed };
  };
  const all = surface(() => true);
  const front = all.depth;
  const solo = [surface((prim) => prim.region === "cup").depth, surface((prim) => prim.region === "mic").depth];

  // A line along an edge shows where nothing around it is nearer.
  marks?.edges.forEach((edge, e) => {
    if (marks.shows[e]) return;
    const points = projected[edge.p];
    const a = edge.from * 3, b = edge.to * 3;
    for (let step = 0; step <= 4; step++) {
      const s = step / 4;
      const px = Math.floor(points[a] + (points[b] - points[a]) * s), py = Math.floor(points[a + 1] + (points[b + 1] - points[a + 1]) * s);
      const near = points[a + 2] + (points[b + 2] - points[a + 2]) * s;
      for (let y = py - 1; y <= py + 1; y++) {
        for (let x = px - 1; x <= px + 1; x++) {
          if (x >= 0 && x < size && y >= 0 && y < size && near >= all.pushed[y * size + x] * (1 - 3e-4)) {
            marks.shows[e] = 1;
            return;
          }
        }
      }
    }
  });

  // The outline: the far side of a slightly larger copy, where nothing nearer covers it.
  let base = 0;
  prims.forEach((prim, p) => {
    const points = swollen[p];
    for (let t = 0; t < prim.index.length / 3; t++) {
      const [a, b, c] = [prim.index[3 * t] * 3, prim.index[3 * t + 1] * 3, prim.index[3 * t + 2] * 3];
      let shows = false;
      const away = raster(points, a, b, c, true, (i, near, slope, inside) => {
        if (near >= all.pushed[i] * (1 - 1e-4)) shows = true;
        if (inside && near >= front[i] * (1 - 1e-4) && near > rim[i]) rim[i] = near;
      }, seen ? REACH : 0);
      if (seen && away && (shows || clear(all.pushed, points, a, b, c))) seen[base + t] = 1;
    }
    base += prim.index.length / 3;
  });
  return { front, solo, rim };
}
