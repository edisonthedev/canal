import { describe, expect, it } from "vitest";
import { forgetToken, rememberToken, savedToken } from "./remember";

const TOKEN = "0123456789abcdef0123456789abcdef";

function store(start?: string) {
  let held = start ?? null;
  return { getItem: () => held, setItem: (_: string, value: string) => void (held = value), removeItem: () => void (held = null) };
}

describe("remembering the pairing", () => {
  it("gives back what was kept until it is forgotten", () => {
    const s = store();
    expect(savedToken(s)).toBeNull();
    rememberToken(TOKEN, s);
    expect(savedToken(s)).toBe(TOKEN);
    forgetToken(s);
    expect(savedToken(s)).toBeNull();
  });

  it("ignores anything that is not a token", () => {
    for (const junk of ["", "abc", TOKEN.toUpperCase(), `${TOKEN}0`, "<script>"]) expect(savedToken(store(junk))).toBeNull();
  });

  it("carries on when storage refuses", () => {
    const full = { setItem: () => { throw new Error("quota"); } };
    expect(() => rememberToken(TOKEN, full)).not.toThrow();
    expect(savedToken(undefined)).toBeNull();
  });
});
