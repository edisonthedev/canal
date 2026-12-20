/**
 * What the app knows about the headset, and how it changes it without hammering it.
 *
 * Canal refuses a control that is still applying its last change, so the app waits instead of
 * being refused: switches and presets are locked meanwhile, while sliders stay draggable and only
 * the newest position is sent once the control has settled. What is shown after a change is what
 * the device reports back, not what was asked for.
 *
 * Someone who keeps on changing things is slowed down by Canal, which says so in its answers. The
 * app then locks what Canal would refuse, and a change it did refuse stays where it was put and
 * is sent when its time comes.
 *
 * Canal or the headset can vanish at any moment. Anything that could have made what is shown
 * untrue marks it stale, and it is all read again as soon as that is possible.
 */

import { noteError, plainVersion } from "./about";
import { NotPaired, type Answer, type Battery, type CanalClient, type Control, type Pace, type Value } from "./canal";
import { UNREPORTED } from "./version";

export type Bridge = Pick<CanalClient, "controls" | "state" | "set" | "resetEq" | "battery" | "apply">;

const UNREACHABLE = "Could not reach Canal.";
/** What is said while Canal holds everything back. */
export const HOLDING = "Sending to your headset. One moment.";
/** How often a switch or preset is offered again before giving up on it. */
const TRIES = 5;
/** Coming back to the page after this long, the settings are read again: they may have moved. */
const AWAY_MS = 30_000;

export class Headset {
  controls = $state.raw<Control[]>([]);
  battery = $state.raw<Battery | null>(null);
  /** The version of the Canal being talked to; `null` until it has been read. */
  version = $state<string | null>(null);
  /** The Razer library's and Windows' versions, when this Canal says them (0.9.0 does not). */
  razer = $state<string | null>(null);
  windows = $state<string | null>(null);
  values =$state<Record<string, Value>>({});
  errors = $state<Record<string, string>>({});
  locked = $state<Record<string, boolean>>({});
  resetting = $state<Record<string, boolean>>({});
  reading = $state(false);
  /** While a profile is being applied: nothing else is changed meanwhile. */
  applying = $state(false);
  /** While Canal spaces out the heavy controls: how long they are waiting, in ms. Else 0. */
  slowed = $state(0);
  /** While Canal accepts nothing at all: for how long, in ms. Else 0. */
  held = $state(0);
  /** When the wait being shown ends, by `Date.now()`, for anything that starts showing it late. */
  readyAt = 0;
  /** False once Canal itself has stopped answering. */
  reachable = $state(true);
  /** How many checks in a row got nothing from the headset, and from Canal. */
  #unheard = 0;
  #unanswered = 0;

  readonly #bridge: Bridge;
  readonly #lost: (error: NotPaired) => void;
  /** The last value the device itself reported, to fall back to when a change fails. */
  readonly #confirmed = new Map<string, Value>();
  /** Counts local edits, so a late answer never overwrites something newer. */
  readonly #edits = new Map<string, number>();
  readonly #pending = new Map<string, Value>();
  readonly #timers = new Set<ReturnType<typeof setTimeout>>();
  #readAgain = false;
  #closed = false;
  #checking = false;
  #stale = false;
  #readAt = 0;

  constructor(bridge: Bridge, lost: (error: NotPaired) => void) {
    this.#bridge = bridge;
    this.#lost = lost;
  }

  /** While Canal is slowing or holding changes: how long that wait is, in ms. Else 0. */
  get cooling(): number {
    return this.held || this.slowed;
  }

  /** Whether the headset is switched on and in range; `null` until it has been read. */
  get present(): boolean | null {
    return this.battery === null ? null : "connected" in this.battery && this.battery.connected;
  }

  /**
   * A light look at whether the headset is still there, for calling every few seconds. It takes
   * two misses in a row to say otherwise, so one bad reading does not blank the screen.
   */
  async check(): Promise<void> {
    if (await this.#look()) {
      if (this.#stale && this.present) await this.refresh().catch(() => {});
    }
  }

  /** For when the page comes back into view. */
  async wake(): Promise<void> {
    if (Date.now() - this.#readAt > AWAY_MS) this.#stale = true;
    await this.check();
  }

  /** Asks for the battery. True if Canal answered and the headset is there. */
  async #look(): Promise<boolean> {
    // While a profile is applied Canal answers nothing else, which must not look like it has gone.
    if (this.reading || this.applying || this.#checking || this.#closed) return false;
    this.#checking = true;
    let battery: Battery;
    try {
      battery = await this.#bridge.battery();
    } catch (error) {
      if (error instanceof NotPaired) this.#lost(error);
      else if (++this.#unanswered >= 2) {
        this.reachable = false;
        this.#stale = true;
      }
      return false;
    } finally {
      this.#checking = false;
    }
    if (this.#closed) return false;
    this.#unanswered = 0;
    this.reachable = true;

    const heard = "connected" in battery && battery.connected;
    if (!heard && this.present && ++this.#unheard < 2) return false;
    // It may have been switched off for a while: what was read before may no longer hold.
    if (!heard) this.#stale = true;
    else this.#unheard = 0;
    this.battery = battery;
    return heard;
  }

  /** Reads everything. Also fetches the control list, if that has not worked yet. */
  async refresh(): Promise<void> {
    if (this.reading) {
      this.#readAgain = true;
      return;
    }
    this.reading = true;
    try {
      // The lists of choices come from the sound engine, which may not have been there before.
      if (this.controls.length === 0 || this.controls.some((c) => c.kind === "choice" && !c.choices?.length)) {
        this.controls = await this.#bridge.controls();
      }
      do {
        this.#readAgain = false;
        const before = new Map(this.#edits);
        const state = await this.#bridge.state();
        if (this.#closed) return;
        this.version = state.version ?? UNREPORTED;
        this.razer = plainVersion(state.razer);
        this.windows = plainVersion(state.windows);
        const unread = Object.values(state.errors).find(Boolean);
        if (unread) noteError(unread);
        this.battery = state.battery;
        this.reachable = true;
        for (const { id } of this.controls) {
          if (this.#edits.get(id) !== before.get(id) || this.locked[id]) continue;
          const value = state.values[id];
          if (value !== undefined) {
            this.values[id] = value;
            this.#confirmed.set(id, value);
          }
          this.errors[id] = state.errors[id] ?? "";
        }
      } while (this.#readAgain);
      this.#stale = false;
      this.#readAt = Date.now();
    } catch (error) {
      this.#stale = true;
      throw error;
    } finally {
      this.reading = false;
    }
  }

  /** Whether the ladder is keeping this control waiting. */
  waiting(control: Control): boolean {
    return this.held > 0 || (control.heavy === true && this.slowed > 0);
  }

  /** Shows a value while it is being dragged, without sending it. */
  preview(id: string, value: Value): void {
    this.values[id] = value;
    this.#bump(id);
  }

  change(control: Control, value: Value): void {
    const { id } = control;
    if (this.#closed || this.applying || this.resetting[id]) return;
    if (!isContinuous(control) && (this.locked[id] || this.waiting(control))) return;
    this.preview(id, value);
    if (this.locked[id]) this.#pending.set(id, value);
    else void this.#send(control, value);
  }

  async resetEq(control: Control): Promise<void> {
    const { id } = control;
    if (this.#closed || this.applying || this.locked[id] || this.waiting(control)) return;
    this.locked[id] = this.resetting[id] = true;
    this.errors[id] = "";
    let wait = control.settle_ms;
    try {
      const outcome = await this.#offer(() => this.#bridge.resetEq(id));
      if (!outcome) return;
      if (outcome.ok) {
        this.preview(id, outcome.value);
        this.#confirmed.set(id, outcome.value);
      } else {
        this.errors[id] = outcome.error;
        noteError(outcome.error);
        wait = outcome.retry_after_ms ?? wait;
      }
    } catch (error) {
      this.resetting[id] = false;
      this.#failed(id, error);
      return;
    }
    this.#later(wait, () => {
      this.locked[id] = this.resetting[id] = false;
    });
  }

  /**
   * Applies a profile's settings as one change, and returns what to tell the user: nothing when
   * all of it went through. Refused for pacing, it waits and tries again.
   */
  async apply(values: Record<string, Value>): Promise<string> {
    // A profile moves heavy controls, so it waits out the ladder like any one of them.
    if (this.#closed || this.applying || this.reading || this.cooling > 0) return "";
    this.applying = true;
    const ids = Object.keys(values);
    // Anything still waiting to be sent would undo part of the profile, and a late answer to an
    // earlier change must not cover what the profile set.
    for (const id of ids) {
      this.#pending.delete(id);
      this.#bump(id);
    }
    try {
      const outcome = await this.#offer(() => this.#bridge.apply(values));
      if (!outcome) return "";
      if (!outcome.ok) {
        noteError(outcome.error);
        return outcome.error;
      }
      const { value } = outcome;
      for (const [id, held] of Object.entries(value.values)) {
        this.values[id] = held;
        this.#confirmed.set(id, held);
      }
      for (const id of ids) this.errors[id] = value.errors[id] ?? "";
      const failed = this.controls.filter((control) => value.errors[control.id]).map((control) => control.label);
      const why = Object.values(value.errors).find(Boolean);
      if (why) noteError(why);
      return failed.length ? `Not applied: ${failed.join(", ")}` : "";
    } catch (error) {
      // Lowered before the look below, which does nothing while a profile is being applied.
      this.applying = false;
      this.#stale = true;
      if (error instanceof NotPaired) {
        this.#lost(error);
        return "";
      }
      void this.#look();
      noteError(UNREACHABLE);
      return UNREACHABLE;
    } finally {
      this.applying = false;
    }
  }

  /** Drops anything still waiting to be sent. */
  close(): void {
    this.#closed = true;
    for (const timer of this.#timers) clearTimeout(timer);
    this.#timers.clear();
    this.#pending.clear();
  }

  /**
   * Sends something, and sends it again while Canal says not yet. Returns the last answer, or
   * nothing once this has been closed.
   */
  async #offer<T>(send: () => Promise<Answer<T>>): Promise<Answer<T> | null> {
    for (let tries = 1; ; tries++) {
      const outcome = await send();
      if (this.#closed) return null;
      this.#paced(outcome.pace);
      if (outcome.ok || outcome.retry_after_ms === undefined || tries >= TRIES) return outcome;
      const retry = outcome.retry_after_ms;
      await new Promise<void>((resolve) => this.#later(retry, resolve));
    }
  }

  /** Marks a value as newer than any answer still on its way. */
  #bump(id: string): void {
    this.#edits.set(id, (this.#edits.get(id) ?? 0) + 1);
  }

  async #send(control: Control, value: Value, tries = 1): Promise<void> {
    const { id } = control;
    this.locked[id] = true;
    this.errors[id] = "";
    const edit = this.#edits.get(id);
    let wait = control.settle_ms;
    let again = 0;
    try {
      const outcome = await this.#bridge.set(id, value);
      if (this.#closed) return;
      this.#paced(outcome.pace);
      if (outcome.ok) {
        this.#confirmed.set(id, outcome.value);
        if (this.#edits.get(id) === edit) this.values[id] = outcome.value;
        // A preset moves other settings with it, so read them all again.
        if (control.kind === "choice") this.refresh().catch((error: unknown) => this.#report(id, error));
      } else if (outcome.retry_after_ms !== undefined && (isContinuous(control) || tries < TRIES)) {
        // Not yet. The control stays where the user put it and is sent when Canal will take it.
        wait = outcome.retry_after_ms;
        if (!this.#pending.has(id)) {
          this.#pending.set(id, value);
          again = tries;
        }
      } else {
        this.errors[id] = outcome.error;
        noteError(outcome.error);
        wait = outcome.retry_after_ms ?? wait;
        this.#pending.delete(id);
        this.#revert(id);
      }
    } catch (error) {
      this.#failed(id, error);
      return;
    }
    this.#later(wait, () => {
      const next = this.#pending.get(id);
      if (next === undefined) {
        this.locked[id] = false;
      } else {
        this.#pending.delete(id);
        void this.#send(control, next, again + 1);
      }
    });
  }

  /**
   * Takes note of the ladder. A wait already being shown is left to run out: Canal does not let
   * hammering stretch one, so later answers only ever report what is left of it.
   */
  #paced(pace: Pace | undefined): void {
    if (!pace || pace.hold_ms <= 0) return;
    const which = pace.level >= 3 ? "held" : "slowed";
    if (this[which] > 0) return;
    this[which] = pace.hold_ms;
    this.readyAt = Math.max(this.readyAt, Date.now() + pace.hold_ms);
    this.#later(pace.hold_ms, () => (this[which] = 0));
  }

  #failed(id: string, error: unknown): void {
    this.#pending.delete(id);
    this.#revert(id);
    this.locked[id] = false;
    this.#report(id, error);
  }

  #report(id: string, error: unknown): void {
    if (error instanceof NotPaired) return this.#lost(error);
    this.errors[id] = UNREACHABLE;
    noteError(UNREACHABLE);
    // Ask again at once, so a Canal that has gone is noticed now and not at the next check.
    this.#unanswered++;
    this.#stale = true;
    void this.#look();
  }

  #revert(id: string): void {
    const value = this.#confirmed.get(id);
    if (value !== undefined) this.values[id] = value;
  }

  #later(ms: number, action: () => unknown): void {
    const timer = setTimeout(() => {
      this.#timers.delete(timer);
      action();
    }, ms);
    this.#timers.add(timer);
  }
}

const isContinuous = (control: Control) => control.kind === "slider" || control.kind === "eq";
