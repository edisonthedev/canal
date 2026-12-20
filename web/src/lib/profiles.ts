/**
 * Profiles: named sets of sound and microphone settings, kept in this browser so that Canal still
 * writes nothing to disk. What a profile holds is whatever Canal marks as part of one.
 */

import type { Control, Value } from "./canal";

export interface Profile {
  id: string;
  name: string;
  values: Record<string, Value>;
}

export interface Saved {
  profiles: Profile[];
  /** The one applied or saved last, so that drifting away from it can be shown. */
  last: string | null;
}

export const MAX_PROFILES = 6;
/** Short enough to sit whole in its place in the dock. */
export const NAME_LENGTH = 14;
const KEY = "canal-profiles";

/** Whether Canal would take this value for this control. A profile never holds one it would not. */
function fits(control: Control, value: unknown): value is Value {
  const within = (n: unknown, min: number, max: number) => typeof n === "number" && n >= min && n <= max;
  switch (control.kind) {
    case "toggle":
      return typeof value === "boolean";
    case "choice":
      // A name the engine does not list (a blank, or one of Synapse's own) cannot be chosen again.
      return typeof value === "string" && !!control.choices?.includes(value);
    case "slider":
      return within(value, control.min ?? -Infinity, control.max ?? Infinity);
    case "eq":
      return Array.isArray(value) && value.length === 10 && value.every((band) => within(band, -12, 12));
  }
}

/** The settings of `values` that belong in a profile and can be put back. */
export function snapshot(controls: Control[], values: Record<string, Value>): Record<string, Value> {
  const kept: Record<string, Value> = {};
  for (const control of controls) {
    const value = values[control.id];
    if (control.profile && fits(control, value)) kept[control.id] = Array.isArray(value) ? [...value] : value;
  }
  return kept;
}

const same = (a: Value, b: Value) =>
  Array.isArray(a) ? Array.isArray(b) && a.length === b.length && a.every((n, i) => Math.abs(n - b[i]!) < 0.01) : a === b;

/** The controls that are no longer as the profile saved them. What cannot be read is left out. */
export function differences(profile: Profile, controls: Control[], values: Record<string, Value>): string[] {
  const saved = snapshot(controls, profile.values);
  return Object.keys(saved).filter((id) => values[id] !== undefined && values[id] !== null && !same(saved[id]!, values[id]!));
}

/**
 * Which profile to mark. One that matches the headset is it, the last used first. Otherwise the
 * last used one is still marked, as changed.
 */
export function activeProfile({ profiles, last }: Saved, controls: Control[], values: Record<string, Value>): { id: string | null; changed: boolean } {
  const known = (profile: Profile) => Object.keys(snapshot(controls, profile.values)).some((id) => values[id] !== undefined && values[id] !== null);
  const matches = (profile: Profile) => known(profile) && differences(profile, controls, values).length === 0;
  const used = profiles.find((profile) => profile.id === last);
  const matching = used && matches(used) ? used : profiles.find(matches);
  if (matching) return { id: matching.id, changed: false };
  return used && known(used) ? { id: used.id, changed: true } : { id: null, changed: false };
}

export function nextName(profiles: Profile[]): string {
  let n = profiles.length + 1;
  while (profiles.some((profile) => profile.name === `Profile ${n}`)) n++;
  return `Profile ${n}`;
}

const isValue = (value: unknown): value is Value =>
  typeof value === "boolean" || typeof value === "string" || Number.isFinite(value) || (Array.isArray(value) && value.every((n) => Number.isFinite(n)));

const isObject = (value: unknown): value is Record<string, unknown> => typeof value === "object" && value !== null && !Array.isArray(value);

/** Reads what was saved. Anything not as written is dropped rather than trusted. */
export function loadProfiles(store: Pick<Storage, "getItem"> | undefined = storage()): Saved {
  let read: unknown;
  try {
    read = JSON.parse(store?.getItem(KEY) ?? "null");
  } catch {
    read = null;
  }
  if (!isObject(read) || !Array.isArray(read.profiles)) return { profiles: [], last: null };
  const profiles: Profile[] = [];
  for (const item of read.profiles as unknown[]) {
    if (!isObject(item) || typeof item.id !== "string" || typeof item.name !== "string" || !isObject(item.values)) continue;
    const values = Object.fromEntries(Object.entries(item.values).filter((entry): entry is [string, Value] => isValue(entry[1])));
    const name = item.name.trim().slice(0, NAME_LENGTH);
    if (name && !profiles.some((profile) => profile.id === item.id)) profiles.push({ id: item.id, name, values });
    if (profiles.length === MAX_PROFILES) break;
  }
  return { profiles, last: typeof read.last === "string" ? read.last : null };
}

/** False if the browser would not keep them. */
export function saveProfiles(saved: Saved, store: Pick<Storage, "setItem"> | undefined = storage()): boolean {
  try {
    store?.setItem(KEY, JSON.stringify(saved));
    return !!store;
  } catch {
    return false;
  }
}

/** Merely touching `localStorage` throws where storage is blocked. */
function storage(): Storage | undefined {
  try {
    return globalThis.localStorage;
  } catch {
    return undefined;
  }
}
