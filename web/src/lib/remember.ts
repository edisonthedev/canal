/**
 * Keeps the pairing token over a reload of the tab. It lives in the tab's own session storage: it
 * is gone when the tab closes, no other tab can read it, and Canal stops honouring it when it
 * exits. A browser that refuses storage just means connecting again after a reload.
 */

const KEY = "canal-token";

export function savedToken(store: Pick<Storage, "getItem"> | undefined = storage()): string | null {
  const token = store?.getItem(KEY);
  return token && /^[0-9a-f]{32}$/.test(token) ? token : null;
}

export function rememberToken(token: string, store: Pick<Storage, "setItem"> | undefined = storage()): void {
  try {
    store?.setItem(KEY, token);
  } catch {
    // Full or forbidden: not worth mentioning.
  }
}

export function forgetToken(store: Pick<Storage, "removeItem"> | undefined = storage()): void {
  store?.removeItem(KEY);
}

/** Merely touching a storage area throws where storage is blocked. */
export function storage(area: "localStorage" | "sessionStorage" = "sessionStorage"): Storage | undefined {
  try {
    return globalThis[area];
  } catch {
    return undefined;
  }
}
