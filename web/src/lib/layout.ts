/**
 * Turns Canal's flat control list into what people expect to see: a level sits under the switch
 * it belongs to, mute sits beside its volume, and an equalizer keeps its preset with it. Anything
 * the rules do not recognise is still shown, on its own.
 */

import type { Control } from "./canal";

export type Section =
  | { kind: "level"; level: Control; mute?: Control }
  | { kind: "feature"; toggle: Control; amount?: Control }
  | { kind: "equalizer"; bands: Control; toggle?: Control; preset?: Control }
  | { kind: "single"; control: Control };

export const sectionKey = (section: Section): string =>
  section.kind === "level" ? section.level.id : section.kind === "feature" ? section.toggle.id : section.kind === "equalizer" ? section.bands.id : section.control.id;

/** The sections of one group, levels first and equalizers last. */
export function arrange(controls: Control[]): Section[] {
  const byId = new Map(controls.map((control) => [control.id, control]));
  const used = new Set<string>();
  const take = (id: string, kind: Control["kind"]): Control | undefined => {
    const found = byId.get(id);
    if (!found || found.kind !== kind || used.has(id)) return undefined;
    used.add(id);
    return found;
  };

  // Equalizers claim their switch and preset before anything else can.
  const equalizers: Section[] = [];
  for (const bands of controls.filter((control) => control.kind === "eq")) {
    used.add(bands.id);
    const toggle = bands.id.endsWith("_gains") ? take(bands.id.slice(0, -"_gains".length), "toggle") : undefined;
    const preset = take(bands.id === "eq" ? "preset" : bands.id.replace(/_eq_gains$/, "_preset"), "choice");
    equalizers.push({ kind: "equalizer", bands, ...(toggle && { toggle }), ...(preset && { preset }) });
  }

  const levels: Section[] = [];
  for (const level of controls.filter((control) => control.kind === "slider" && control.id.endsWith("volume"))) {
    used.add(level.id);
    const mute = take(level.id.replace(/volume$/, "mute"), "toggle");
    levels.push({ kind: "level", level, ...(mute && { mute }) });
  }

  const rest: Section[] = [];
  for (const control of controls) {
    if (used.has(control.id)) continue;
    if (control.kind === "toggle") {
      used.add(control.id);
      const amount = take(`${control.id}_level`, "slider") ?? take(`${control.id}_minutes`, "slider");
      rest.push({ kind: "feature", toggle: control, ...(amount && { amount }) });
    }
  }
  for (const control of controls) {
    if (!used.has(control.id)) rest.push({ kind: "single", control });
  }

  return [...levels, ...rest, ...equalizers];
}
