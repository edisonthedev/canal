/** The camera's small amount of physics, kept apart from WebGL so it can be tested. */

export type Part = "sound" | "mic" | "headset";
export type View = "home" | Part;

export interface Pose {
  /** Turn and tilt of the model, in radians. */
  yaw: number;
  pitch: number;
  distance: number;
  /** The point of the model the camera looks at. */
  x: number;
  y: number;
  z: number;
}

/**
 * The mic boom is on the wearer's left, which is +x. At home the model is turned so that one ear
 * cup, the mic and the headband are all in sight, each with its marker.
 */
export const VIEWS: Record<View, Pose> = {
  home: { yaw: 0.45, pitch: 0.1, distance: 6.4, x: 0, y: -0.18, z: 0.15 },
  sound: { yaw: 1.12, pitch: 0.08, distance: 5.6, x: -0.75, y: -0.42, z: 0 },
  mic: { yaw: -0.8, pitch: 0.12, distance: 4.9, x: 0.45, y: -0.68, z: 1.1 },
  headset: { yaw: 0.25, pitch: 0.45, distance: 7.1, x: 0, y: -0.2, z: 0.4 },
};

/**
 * Moves `from` toward `goal`, faster when further away, independent of frame rate. Lands exactly
 * on the goal once close, so the render loop knows it can stop.
 */
export function approach(from: number, goal: number, seconds: number, rate: number): number {
  const next = from + (goal - from) * (1 - Math.exp(-rate * seconds));
  return Math.abs(goal - next) < 0.001 ? goal : next;
}

/** A narrow space needs the camera further back to fit the same headset. */
export function fit(distance: number, aspect: number): number {
  return distance * Math.max(1, 1.05 / aspect);
}
