/**
 * Draws the headset. A frame is requested only while something is changing. The effects of an
 * open menu move for a few seconds after the page was last touched, then hold still, so a page
 * left alone costs no CPU or GPU.
 */

import { ACESFilmicToneMapping, DirectionalLight, HemisphereLight, PerspectiveCamera, Scene, Vector3, WebGLRenderer } from "three";
import type { Effect } from "./effects-map";
import { buildEffects } from "./effects";
import { ACCENT, DANGER, loadHeadset, type Anchors } from "./model";
import { VIEWS, approach, fit, type Part, type Pose, type View } from "./motion";

/** Where a part of the headset is on the canvas, in CSS pixels, and whether it faces the camera. */
export interface Marker {
  part: Part;
  x: number;
  y: number;
  facing: boolean;
}

export interface Scene3D {
  /** `shiftX` and `shiftY` are the fractions of the canvas to move the picture left and up. */
  show(view: View, shiftX: number, shiftY: number): void;
  setEffects(effects: readonly Effect[]): void;
  setMuted(sound: boolean, mic: boolean): void;
  /** Sends a ring of sound out of each cup, if the sound menu is open. */
  pulse(): void;
  /** The page was used: let the effects move for a while. */
  touch(): void;
  dispose(): void;
}

const PULSE_SECONDS = 1.1;
const CAMERA_RATE = 4.5;
const LIVELY_SECONDS = 6;
/** Effects alone are drawn at half rate; nobody can tell and it halves the work. */
const AMBIENT_FRAME_MS = 32;

/** A marker for each part: where it sits on the model and which way that surface looks. */
const markersOn = (anchors: Anchors): { part: Part; at: Vector3; facing: Vector3 }[] => [
  { part: "sound", at: anchors.sound, facing: new Vector3(-1, 0, 0) },
  { part: "mic", at: anchors.mic, facing: new Vector3(0.2, 0, 1) },
  { part: "headset", at: anchors.headset, facing: new Vector3(0, 1, 0.4) },
];

/**
 * Fails if the browser cannot give a WebGL2 context or the model cannot be loaded; the app
 * carries on without the picture.
 */
export async function createScene(canvas: HTMLCanvasElement, first: View, still: boolean, onMarkers: (markers: Marker[]) => void): Promise<Scene3D> {
  const renderer = new WebGLRenderer({ canvas, antialias: true, alpha: true, powerPreference: "low-power" });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio, 2));
  renderer.toneMapping = ACESFilmicToneMapping;

  const scene = new Scene();
  const camera = new PerspectiveCamera(30, 1, 0.1, 40);
  const model = await loadHeadset().catch((error: unknown) => {
    renderer.dispose();
    throw error;
  });
  scene.add(model.root);
  const effects = buildEffects(model.root, model.anchors, ACCENT);
  const anchored = markersOn(model.anchors);

  scene.add(new HemisphereLight(0xdde6ff, 0x171a20, 2.4));
  const key = new DirectionalLight(0xffffff, 3.2);
  key.position.set(-3, 4, 4);
  const rim = new DirectionalLight(ACCENT, 1.4);
  rim.position.set(3, 1.5, -4);
  const edge = new DirectionalLight(0xaab8ff, 1.0);
  edge.position.set(4, 0, 2);
  const front = new DirectionalLight(0xffffff, 0.9);
  front.position.set(0.5, 0.5, 6);
  scene.add(key, rim, edge, front);

  let view = first;
  let shiftX = 0;
  let shiftY = 0;
  const shift = { x: 0, y: 0 };
  let soundMuted = false;
  let micMuted = false;
  // The first appearance swings in from a little further round and further away.
  const pose: Pose = { ...VIEWS[first] };
  if (!still) {
    pose.yaw -= 0.9;
    pose.distance += 1.8;
  }
  let dragYaw = 0;
  let dragPitch = 0;
  let dragging = false;
  let cupGlow = 0.15;
  let micGlow = 0.15;
  let pulseAge = Infinity;
  let lively = still ? 0 : LIVELY_SECONDS;
  let time = 0;
  let frame = 0;
  let last = 0;
  let dirty = true;
  let shown = "";

  const target = new Vector3();
  const point = new Vector3();
  const normal = new Vector3();
  const toCamera = new Vector3();

  function draw(now: number): void {
    frame = 0;
    const elapsed = last ? (now - last) / 1000 : 1 / 60;
    // While only the effects are moving, skip every other frame.
    if (!dirty && last && now - last < AMBIENT_FRAME_MS) return request();
    const seconds = Math.min(elapsed, 0.05);
    last = now;
    const rate = still ? 1000 : CAMERA_RATE;
    let moving = false;
    const step = (from: number, goal: number, speed = rate) => {
      const next = approach(from, goal, seconds, speed);
      if (next !== goal) moving = true;
      return next;
    };

    const goal = VIEWS[view];
    for (const part of ["yaw", "pitch", "distance", "x", "y", "z"] as const) pose[part] = step(pose[part], goal[part]);
    shift.x = step(shift.x, shiftX);
    shift.y = step(shift.y, shiftY);
    if (!dragging) {
      dragYaw = step(dragYaw, 0);
      dragPitch = step(dragPitch, 0);
    }

    cupGlow = step(cupGlow, soundMuted ? 1.6 : view === "sound" ? 0.9 : 0.25);
    micGlow = step(micGlow, micMuted ? 2.2 : view === "mic" ? 1.2 : 0.25);
    for (const light of model.cupLights) {
      light.emissiveIntensity = cupGlow;
      light.emissive.setHex(soundMuted ? DANGER : ACCENT);
    }
    for (const light of model.micLights) {
      light.emissiveIntensity = micGlow;
      light.emissive.setHex(micMuted ? DANGER : ACCENT);
    }

    const pulsing = pulseAge < PULSE_SECONDS;
    if (pulsing) {
      pulseAge += seconds;
      moving = true;
    }
    const progress = Math.min(pulseAge / PULSE_SECONDS, 1);
    for (const ring of model.pulses) {
    if (model.focus.update(seconds, view, still)) moving = true;
      ring.visible = pulsing;
      ring.scale.setScalar(1 + progress * 0.75);
      ring.position.x = 0.27 + progress * 0.3;
    }
    model.pulseMaterial.opacity = (1 - progress) * 0.8;

    if (effects.update(seconds, time, view, still)) moving = true;

    model.root.rotation.set(pose.pitch + dragPitch, pose.yaw + dragYaw, 0);
    model.root.updateMatrixWorld();
    target.set(pose.x, pose.y, pose.z).applyMatrix4(model.root.matrixWorld);
    const { clientWidth: width, clientHeight: height } = canvas;
    // Room left once a panel has taken its share: fit the headset to that.
    const roomWidth = width * (1 - 2 * shift.x);
    const roomHeight = height * (1 - 2 * shift.y);
    const distance = fit(pose.distance, roomWidth / Math.max(roomHeight, 1)) / (1 - 1.75 * shift.y);
    camera.setViewOffset(width, height, shift.x * width, shift.y * height, width, height);
    camera.position.set(target.x, target.y, target.z + distance);
    camera.lookAt(target);
    camera.updateMatrixWorld();
    renderer.render(scene, camera);
    mark(width, height);

    const ambient = !still && lively > 0 && effects.showing();
    if (ambient) {
      // Slows to a stop over the last second instead of freezing mid-motion.
      time += seconds * Math.min(lively, 1);
      lively -= seconds;
    }
    dirty = moving || dragging;
    if (dirty || ambient) request();
    else last = 0;
  }

  function mark(width: number, height: number): void {
    const markers = anchored.map(({ part, at, facing }) => {
      point.copy(at).applyMatrix4(model.root.matrixWorld);
      normal.copy(facing).applyQuaternion(model.root.quaternion).normalize();
      toCamera.copy(camera.position).sub(point).normalize();
      const towards = normal.dot(toCamera) > 0.12;
      point.project(camera);
      const x = Math.round(((point.x + 1) / 2) * width);
      const y = Math.round(((1 - point.y) / 2) * height);
      // A marker half off the screen is no use to anyone.
      const onScreen = x > 24 && x < width - 24 && y > 24 && y < height - 24;
      return { part, x, y, facing: towards && onScreen };
    });
    const next = JSON.stringify(markers);
    if (next !== shown) {
      shown = next;
      onMarkers(markers);
    }
  }

  function request(): void {
    if (!frame) frame = requestAnimationFrame(draw);
  }

  /** Something changed: draw at full rate until it settles. */
  function changed(): void {
    dirty = true;
    lively = still ? 0 : LIVELY_SECONDS;
    request();
  }

  const resize = new ResizeObserver(() => {
    const { clientWidth: width, clientHeight: height } = canvas;
    if (!width || !height) return;
    renderer.setSize(width, height, false);
    camera.aspect = width / height;
    changed();
  });
  resize.observe(canvas);

  // Drag to look around; it springs back on release.
  let fromX = 0;
  let fromY = 0;
  const down = (event: PointerEvent) => {
    dragging = true;
    fromX = event.clientX;
    fromY = event.clientY;
    canvas.setPointerCapture(event.pointerId);
  };
  const move = (event: PointerEvent) => {
    if (!dragging) return;
    dragYaw += (event.clientX - fromX) * 0.008;
    dragPitch = Math.max(-0.5, Math.min(0.5, dragPitch + (event.clientY - fromY) * 0.005));
    fromX = event.clientX;
    fromY = event.clientY;
    changed();
  };
  const up = () => {
    dragging = false;
    changed();
  };
  canvas.addEventListener("pointerdown", down);
  canvas.addEventListener("pointermove", move);
  canvas.addEventListener("pointerup", up);
  canvas.addEventListener("pointercancel", up);
  canvas.addEventListener("webglcontextrestored", changed);

  return {
    show(next, x, y) {
      view = next;
      shiftX = x;
      shiftY = y;
      changed();
    },
    setEffects(active) {
      effects.set(active);
      changed();
    },
    setMuted(sound, mic) {
      soundMuted = sound;
      micMuted = mic;
      changed();
    },
    pulse() {
      if (still || view !== "sound") return;
      pulseAge = 0;
      changed();
    },
    touch() {
      if (still) return;
      const resting = lively <= 0;
      lively = LIVELY_SECONDS;
      if (resting && effects.showing()) request();
    },
    dispose() {
      if (frame) cancelAnimationFrame(frame);
      resize.disconnect();
      canvas.removeEventListener("pointerdown", down);
      canvas.removeEventListener("pointermove", move);
      canvas.removeEventListener("pointerup", up);
      canvas.removeEventListener("pointercancel", up);
      canvas.removeEventListener("webglcontextrestored", changed);
      effects.dispose();
      model.dispose();
      renderer.dispose();
    },
  };
}
