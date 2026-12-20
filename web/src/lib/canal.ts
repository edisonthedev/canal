/** Everything the app knows about talking to Canal: pairing, then authenticated requests. */

export const CANAL = "http://127.0.0.1:47821";

export type PairingFailure = "blocked" | "cancelled" | "closed" | "unreachable";

export class PairingError extends Error {
  readonly reason: PairingFailure;
  constructor(reason: PairingFailure) {
    super(`pairing ${reason}`);
    this.reason = reason;
  }
}

/** Canal no longer accepts our token: it was restarted, or something else paired after us. */
export class NotPaired extends Error {
  constructor() {
    super("not paired");
  }
}

export interface PairPopup {
  readonly closed: boolean;
  postMessage(message: unknown, targetOrigin: string): void;
  close(): void;
}

export interface PairMessage {
  origin: string;
  source: unknown;
  data: unknown;
}

/** The parts of `window` that pairing needs, so tests can stand in for the browser. */
export interface PairHost {
  location: { origin: string };
  open(url: string, name: string, features: string): PairPopup | null;
  addEventListener(type: "message", listener: (event: PairMessage) => void): void;
  removeEventListener(type: "message", listener: (event: PairMessage) => void): void;
  setInterval(callback: () => void, ms: number): number;
  clearInterval(id: number): void;
}

type Fetcher = (url: string, init?: RequestInit) => Promise<Response>;
const browserFetch: Fetcher = (url, init) => fetch(url, init);

/**
 * True if Canal answers this site. A "no token" reply counts. If Canal is not running, or was not
 * started for this site, the browser reports both as the same network failure.
 */
export async function isReachable(fetcher: Fetcher = browserFetch, base = CANAL): Promise<boolean> {
  try {
    await fetcher(`${base}/api/battery`, { cache: "no-store" });
    return true;
  } catch {
    return false;
  }
}

/**
 * Opens Canal's pairing window and resolves with the token once the user clicks Allow.
 *
 * Must be called directly from a click, or the browser blocks the window. Messages are only
 * believed when they come from Canal's origin and from the window opened here. `cancel` lets the
 * page give up, for a window that has been lost behind others.
 */
export function pair(host: PairHost, reachable: () => Promise<boolean>, base = CANAL, cancel?: AbortSignal): Promise<string> {
  const url = `${base}/pair?origin=${encodeURIComponent(host.location.origin)}`;
  const popup = host.open(url, "canal-pair", "popup,width=420,height=460");
  if (!popup) return Promise.reject(new PairingError("blocked"));

  return new Promise((resolve, reject) => {
    let done = false;
    let timer = 0;

    const finish = (settle: () => void) => {
      if (done) return;
      done = true;
      host.removeEventListener("message", onMessage);
      host.clearInterval(timer);
      settle();
    };
    const fail = (reason: PairingFailure) => finish(() => reject(new PairingError(reason)));
    cancel?.addEventListener("abort", () => {
      popup.close();
      fail("cancelled");
    });

    const onMessage = (event: PairMessage) => {
      if (event.origin !== base || event.source !== popup) return;
      const data = event.data as { canal?: unknown; token?: unknown } | null;
      if (data?.canal === "hello") {
        popup.postMessage({ canal: "ready" }, base);
      } else if (data?.canal === "denied") {
        fail("cancelled");
      } else if (data?.canal === "token") {
        const token = data.token;
        if (typeof token === "string" && /^[0-9a-f]{32}$/.test(token)) finish(() => resolve(token));
      }
    };

    host.addEventListener("message", onMessage);
    timer = host.setInterval(() => {
      if (popup.closed) fail("closed");
    }, 400);
    void reachable().then((ok) => {
      if (ok || done) return;
      popup.close();
      fail("unreachable");
    });
  });
}

export type Battery =
  | { connected: boolean; percent: number | null; charge: string; millivolts: number }
  | { error: string };

/** A control's value as Canal reports it. `null` means the device cannot be asked. */
export type Value = boolean | number | string | number[] | null;

export interface Control {
  id: string;
  group: string;
  label: string;
  kind: "toggle" | "slider" | "eq" | "choice";
  /** How long Canal leaves this control alone after a change. */
  settle_ms: number;
  /** Set on the controls Canal spaces out when someone keeps on changing things. */
  heavy?: boolean;
  min?: number;
  max?: number;
  step?: number;
  choices?: string[];
  resettable?: boolean;
  /** Set on the controls a profile holds. Canal 0.9.0, which cannot apply one, marks none. */
  profile?: boolean;
}

export interface State {
  /** Canal's own version. Absent from 0.9.0. */
  version?: string;
  /** The Razer library's version, once Canal has loaded it. Absent from 0.9.0. */
  razer?: string;
  /** The Windows version Canal runs on. Absent from 0.9.0. */
  windows?: string;
  battery: Battery;
  values: Record<string, Value>;
  errors: Record<string, string>;
}

/**
 * Sent only while Canal is slowing us down. At level 1 or 2 heavy controls wait `hold_ms` before
 * the next change; at 3 nothing at all is accepted for that long.
 */
export interface Pace {
  level: number;
  hold_ms: number;
}

/** `retry_after_ms` is only present when Canal is pacing us: the same change will work then. */
export type Answer<T> = ({ ok: true; value: T } | { ok: false; error: string; retry_after_ms?: number }) & { pace?: Pace };

export type Outcome = Answer<Value>;

/** What applying a profile did: what moved, what is held now, and why anything could not be. */
export interface Applied {
  changed: string[];
  values: Record<string, Value>;
  errors: Record<string, string>;
}

export type ApplyOutcome = Answer<Applied>;

export class CanalClient {
  readonly #token: string;
  readonly #base: string;
  readonly #fetch: Fetcher;

  constructor(token: string, fetcher: Fetcher = browserFetch, base = CANAL) {
    this.#token = token;
    this.#fetch = fetcher;
    this.#base = base;
  }

  async #call(path: string, body?: object): Promise<unknown> {
    const headers: Record<string, string> = { "X-Bridge-Token": this.#token };
    const init: RequestInit = { headers, cache: "no-store" };
    if (body !== undefined) {
      init.method = "POST";
      init.body = JSON.stringify(body);
      headers["Content-Type"] = "application/json";
    }
    // A Canal that accepts the connection and then says nothing must not leave the app waiting for
    // good. It gives up on a device itself after 45 s; a battery look is quick.
    init.signal = AbortSignal.timeout(path === "/api/battery" ? 12_000 : 50_000);
    const response = await this.#fetch(this.#base + path, init);
    if (response.status === 401) throw new NotPaired();
    return response.json();
  }

  async battery(): Promise<Battery> {
    return (await this.#call("/api/battery")) as Battery;
  }

  async controls(): Promise<Control[]> {
    return (await this.#call("/api/controls")) as Control[];
  }

  /** Reads every control. Takes a few seconds on real hardware. */
  async state(): Promise<State> {
    return (await this.#call("/api/state")) as State;
  }

  async set(id: string, value: Value): Promise<Outcome> {
    return (await this.#call("/api/set", { id, value })) as Outcome;
  }

  async resetEq(id: string): Promise<Outcome> {
    return (await this.#call("/api/eq_reset", { id })) as Outcome;
  }

  /** Sets every setting of a profile in one request. Takes a few seconds on real hardware. */
  async apply(values: Record<string, Value>): Promise<ApplyOutcome> {
    return (await this.#call("/api/apply", { values })) as ApplyOutcome;
  }

  /** Closes Canal on this computer. A web page cannot start it again by itself: see the `canal:` link. */
  async stop(): Promise<void> {
    const answer = (await this.#call("/api/quit", {})) as { ok?: unknown };
    if (answer.ok !== true) throw new Error("Canal did not stop");
  }

  /** Ends the pairing on Canal's side; the token stops working. */
  async unpair(): Promise<void> {
    await this.#call("/api/unpair", {});
  }
}
