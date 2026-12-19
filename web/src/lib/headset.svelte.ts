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
 */

import { NotPaired, type Battery, type CanalClient, type Control, type Pace, type Value } from "./canal";

export type Bridge = Pick<CanalClient, "controls" | "state" | "set" | "resetEq" | "battery">;

const UNREACHABLE = "Could not reach Canal.";
/** How often a switch or preset is offered again before giving up on it. */
const TRIES = 5;

export class Headset {
  controls = $state.raw<Control[]>([]);
  battery = $state.raw<Battery | null>(null);
  values = $state<Record<string, Value>>({});
  errors = $state<Record<string, string>>({});
  locked = $state<Record<string, boolean>>({});
  resetting = $state<Record<string, boolean>>({});
  reading = $state(false);
  /** While Canal spaces out the heavy controls: how long they are waiting, in ms. Else 0. */
  slowed = $state(0);
  /** While Canal accepts nothing at all: for how long, in ms. Else 0. */
  held = $state(0);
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

  constructor(bridge: Bridge, lost: (error: NotPaired) => void) {
    this.#bridge = bridge;
    this.#lost = lost;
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
    if (this.reading || this.#closed) return;
    let battery: Battery;
    try {
      battery = await this.#bridge.battery();
    } catch (error) {
      if (error instanceof NotPaired) this.#lost(error);
      else if (++this.#unanswered >= 2) this.reachable = false;
      return;
    }
    if (this.#closed) return;
    this.#unanswered = 0;
    this.reachable = true;

    const heard = "connected" in battery && battery.connected;
    if (!heard && this.present && ++this.#unheard < 2) return;
    const back = heard && this.present === false;
    if (heard) this.#unheard = 0;
    this.battery = battery;
    // It may have been switched off for a while: what was read before may no longer hold.
    if (back) await this.refresh().catch(() => {});
  }

  /** Reads everything. Also fetches the control list, if that has not worked yet. */
  async refresh(): Promise<void> {
    if (this.reading) {
      this.#readAgain = true;
      return;
    }
    this.reading = true;
    try {
      if (this.controls.length === 0) this.controls = await this.#bridge.controls();
      do {
        this.#readAgain = false;
        const before = new Map(this.#edits);
        const state = await this.#bridge.state();
        if (this.#closed) return;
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
    this.#edits.set(id, (this.#edits.get(id) ?? 0) + 1);
  }

  change(control: Control, value: Value): void {
    const { id } = control;
    if (this.#closed || this.resetting[id]) return;
    if (!isContinuous(control) && (this.locked[id] || this.waiting(control))) return;
    this.preview(id, value);
    if (this.locked[id]) this.#pending.set(id, value);
    else void this.#send(control, value);
  }

  async resetEq(control: Control): Promise<void> {
    const { id } = control;
    if (this.#closed || this.locked[id] || this.waiting(control)) return;
    this.locked[id] = this.resetting[id] = true;
    this.errors[id] = "";
    let wait = control.settle_ms;
    try {
      for (let tries = 1; ; tries++) {
        const outcome = await this.#bridge.resetEq(id);
        if (this.#closed) return;
        this.#paced(outcome.pace);
        if (outcome.ok) {
          this.preview(id, outcome.value);
          this.#confirmed.set(id, outcome.value);
          break;
        }
        const { retry_after_ms: retry } = outcome;
        if (retry === undefined || tries >= TRIES) {
          this.errors[id] = outcome.error;
          wait = retry ?? wait;
          break;
        }
        await new Promise<void>((resolve) => this.#later(retry, resolve));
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

  /** Drops anything still waiting to be sent. */
  close(): void {
    this.#closed = true;
    for (const timer of this.#timers) clearTimeout(timer);
    this.#timers.clear();
    this.#pending.clear();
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
    this.#later(pace.hold_ms, () => (this[which] = 0));
  }

  #failed(id: string, error: unknown): void {
    this.#pending.delete(id);
    this.#revert(id);
    this.locked[id] = false;
    this.#report(id, error);
  }

  #report(id: string, error: unknown): void {
    if (error instanceof NotPaired) this.#lost(error);
    else this.errors[id] = UNREACHABLE;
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
