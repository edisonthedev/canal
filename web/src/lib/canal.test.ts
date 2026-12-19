import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CANAL, CanalClient, NotPaired, isReachable, pair, type PairHost, type PairMessage } from "./canal";

const TOKEN = "0123456789abcdef0123456789abcdef";
const reachable = () => Promise.resolve(true);

/** A stand-in browser: records what pairing does and lets a test play the other side. */
function browser({ blocked = false } = {}) {
  const listeners = new Set<(event: PairMessage) => void>();
  const popup = {
    closed: false,
    sent: [] as [unknown, string][],
    postMessage(message: unknown, origin: string) {
      this.sent.push([message, origin]);
    },
    close() {
      this.closed = true;
    },
  };
  const opened: string[] = [];
  const host: PairHost = {
    location: { origin: "https://app.example" },
    open: (url) => {
      opened.push(url);
      return blocked ? null : popup;
    },
    addEventListener: (_, listener) => void listeners.add(listener),
    removeEventListener: (_, listener) => void listeners.delete(listener),
    setInterval: (callback, ms) => setInterval(callback, ms) as unknown as number,
    clearInterval: (id) => clearInterval(id),
  };
  const say = (data: unknown, origin = CANAL, source: unknown = popup) =>
    listeners.forEach((listener) => listener({ data, origin, source }));
  return { host, popup, opened, listeners, say };
}

beforeEach(() => void vi.useFakeTimers());
afterEach(() => void vi.useRealTimers());

describe("pairing", () => {
  it("can be given up, closing the window", async () => {
    const b = browser();
    const stop = new AbortController();
    const result = pair(b.host, reachable, CANAL, stop.signal);
    stop.abort();
    await expect(result).rejects.toMatchObject({ reason: "cancelled" });
    expect(b.popup.closed).toBe(true);
    expect(b.listeners.size).toBe(0);
  });

  it("opens Canal's window naming this site", () => {
    const b = browser();
    void pair(b.host, reachable);
    expect(b.opened).toEqual([`${CANAL}/pair?origin=https%3A%2F%2Fapp.example`]);
  });

  it("answers the window's hello, to Canal only", () => {
    const b = browser();
    void pair(b.host, reachable);
    b.say({ canal: "hello" });
    expect(b.popup.sent).toEqual([[{ canal: "ready" }, CANAL]]);
  });

  it("resolves with the token and stops listening", async () => {
    const b = browser();
    const result = pair(b.host, reachable);
    b.say({ canal: "token", token: TOKEN });
    await expect(result).resolves.toBe(TOKEN);
    expect(b.listeners.size).toBe(0);
    expect(vi.getTimerCount()).toBe(0);
  });

  it("ignores anyone who is not the window it opened", async () => {
    const b = browser();
    const result = pair(b.host, reachable);
    const forged = { canal: "token", token: "f".repeat(32) };
    b.say(forged, "https://evil.example");
    b.say(forged, "http://127.0.0.1:47822");
    b.say(forged, CANAL, {});
    b.say({ canal: "hello" }, "https://evil.example");
    expect(b.popup.sent).toEqual([]);
    b.say({ canal: "token", token: TOKEN });
    await expect(result).resolves.toBe(TOKEN);
  });

  it("ignores messages that are not a well-formed token", async () => {
    const b = browser();
    const result = pair(b.host, reachable);
    for (const data of [null, "token", 7, {}, { canal: "token" }, { canal: "token", token: 5 }, { canal: "token", token: "short" }]) {
      b.say(data);
    }
    b.say({ canal: "token", token: TOKEN });
    await expect(result).resolves.toBe(TOKEN);
  });

  it("says why it failed", async () => {
    await expect(pair(browser({ blocked: true }).host, reachable)).rejects.toMatchObject({ reason: "blocked" });

    const cancelled = browser();
    const first = expect(pair(cancelled.host, reachable)).rejects.toMatchObject({ reason: "cancelled" });
    cancelled.say({ canal: "denied" });
    await first;

    const closed = browser();
    const second = expect(pair(closed.host, reachable)).rejects.toMatchObject({ reason: "closed" });
    closed.popup.close();
    await vi.advanceTimersByTimeAsync(500);
    await second;
    expect(closed.listeners.size).toBe(0);

    const down = browser();
    await expect(pair(down.host, () => Promise.resolve(false))).rejects.toMatchObject({ reason: "unreachable" });
    expect(down.popup.closed).toBe(true);
  });
});

describe("requests", () => {
  const answer = (status: number, body: unknown) => vi.fn(async () => new Response(JSON.stringify(body), { status }));

  it("counts any answer as reachable and only a network failure as not", async () => {
    await expect(isReachable(answer(401, {}))).resolves.toBe(true);
    await expect(isReachable(() => Promise.reject(new TypeError("failed")))).resolves.toBe(false);
  });

  it("sends the token with every call", async () => {
    const fetcher = answer(200, { connected: true, percent: 80, charge: "discharging", millivolts: 3900 });
    await expect(new CanalClient(TOKEN, fetcher).battery()).resolves.toMatchObject({ percent: 80 });
    expect(fetcher).toHaveBeenCalledWith(`${CANAL}/api/battery`, { headers: { "X-Bridge-Token": TOKEN }, cache: "no-store", signal: expect.any(AbortSignal) });
  });

  it("posts JSON to end the pairing", async () => {
    const fetcher = answer(200, { ok: true });
    await new CanalClient(TOKEN, fetcher).unpair();
    expect(fetcher).toHaveBeenCalledWith(`${CANAL}/api/unpair`, {
      method: "POST",
      body: "{}",
      headers: { "X-Bridge-Token": TOKEN, "Content-Type": "application/json" },
      cache: "no-store",
      signal: expect.any(AbortSignal),
    });
  });

  it("asks Canal to close, and says so if it would not", async () => {
    const fetcher = answer(200, { ok: true });
    await new CanalClient(TOKEN, fetcher).stop();
    expect(fetcher).toHaveBeenCalledWith(`${CANAL}/api/quit`, expect.objectContaining({ method: "POST", body: "{}" }));
    await expect(new CanalClient(TOKEN, answer(403, { ok: false, error: "not available to this page" })).stop()).rejects.toThrow("did not stop");
  });

  it("reports a refused token as no longer paired", async () => {
    await expect(new CanalClient(TOKEN, answer(401, {})).battery()).rejects.toBeInstanceOf(NotPaired);
  });
});
