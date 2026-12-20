import { afterEach, describe, expect, it } from "vitest";
import { browserName, details, forgetError, lastError, noteError, plainVersion, scrub } from "./about";

const KEY = "0123456789abcdef0123456789ABCDEF";
const CHROME = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const EDGE = `${CHROME} Edg/131.0.2903.51`;

afterEach(forgetError);

describe("scrub", () => {
  const paths = [
    String.raw`C:\Users\Jane Doe\AppData\Local\Razer\thx.dll`,
    String.raw`c:\users\jane\x`,
    String.raw`C:\Users\Jane Doe`,
    "C:/Users/jane/AppData",
    String.raw`D:\Games\x.dll`,
    String.raw`\\server\share\jane\x.dll`,
    String.raw`\Users\jane\x`,
    "file:///C:/Users/jane/x.dll",
    "/Users/jane/x",
    "/home/jane/.config/x",
  ];

  it.each(paths)("takes the path out of %s", (path) => {
    for (const text of [path, `could not load ${path} (Win32 error 126)`, `cannot open "${path}": denied`]) {
      const clean = scrub(text);
      expect(clean, text).not.toMatch(/jane|Jane|Doe|Users|server|share|Games|\\|\/home/);
      expect(clean, text).toContain("[path]");
    }
  });

  it("takes out pairing keys and tickets, however they sit in the text", () => {
    for (const text of [KEY, `token ${KEY} refused`, `X-Bridge-Token=${KEY}`, `"${KEY}"`, KEY.toLowerCase(), `a${"b".repeat(40)}`]) {
      const clean = scrub(text);
      expect(clean, text).not.toMatch(/0123456789abcdef|bbbbbbbb/i);
      expect(clean, text).toContain("[key]");
    }
  });

  it("keeps an ordinary message as it is", () => {
    for (const text of [
      "Could not reach Canal.",
      "Razer's THX library was not found. Install Razer Synapse and let it set up the headset once.",
      "refusing to load thxv3native_v1.1.42.1.dll: its digital signature is not valid (trust status 0x800b0109)",
      "The two or more of them and/or the rest",
    ]) {
      expect(scrub(text)).toBe(text);
    }
  });

  it("turns lines into one and keeps it short", () => {
    expect(scrub("one\r\n  two\tthree")).toBe("one two three");
    expect(scrub("word ".repeat(200)).length).toBeLessThanOrEqual(200);
    expect(scrub("   ")).toBe("");
  });
});

describe("plainVersion", () => {
  it("lets numbers through and nothing else", () => {
    for (const ok of ["0.10.0", "1.1.42.1", "10.0.26300", "9"]) expect(plainVersion(ok)).toBe(ok);
    for (const bad of ["", "v1.0", "1.0-beta", "1..0", "1.0\n", " 1.0", String.raw`C:\Users\jane`, KEY, "1.2.3.4.5", "1".repeat(10), 5, null, undefined, {}]) {
      expect(plainVersion(bad), String(bad)).toBeNull();
    }
  });
});

describe("browserName", () => {
  it("keeps the name and major version, never the rest of the user agent", () => {
    expect(browserName(CHROME)).toBe("Chrome 131");
    expect(browserName(EDGE)).toBe("Edge 131");
    expect(browserName("curl/8.0")).toBe("unknown browser");
    expect(browserName("")).toBe("unknown browser");
  });
});

describe("the details to copy", () => {
  const known = { canal: "0.10.0", razer: "1.1.42.1", windows: "10.0.26300", build: "a540f27", userAgent: EDGE, error: "Could not reach Canal." };

  it("lists the versions and the last error", () => {
    expect(details(known)).toBe(
      ["Canal: 0.10.0", "Web app: a540f27", "Razer library: 1.1.42.1", "Windows: 10.0.26300", "Browser: Edge 131", "Last error: Could not reach Canal."].join("\n"),
    );
  });

  it("leaves out what an old or absent Canal cannot say", () => {
    const text = details({ canal: "0.9.0", build: "a540f27", userAgent: CHROME });
    expect(text).toBe(["Canal: 0.9.0", "Web app: a540f27", "Browser: Chrome 131", "Last error: none"].join("\n"));
    expect(details({ canal: null, build: "dev", userAgent: CHROME })).toContain("Canal: not connected");
  });

  it("never holds a pairing key, a user name or a file path, whatever it is given", () => {
    const hostile = [
      String.raw`could not load C:\Users\Jane Doe\AppData\Local\Razer\x.dll (Win32 error 126)`,
      `the token ${KEY} was refused`,
      `file:///C:/Users/jane/x and \\\\pc\\jane\\x and /home/jane/x`,
    ];
    for (const error of hostile) {
      const text = details({ ...known, error });
      expect(text, error).not.toMatch(/jane|Jane|Doe|Users|0123456789abcdef|\\|\/home|file:/);
      // Whatever Canal sends as a version is shown only if it is one.
      const lying = details({ canal: String.raw`C:\Users\jane`, razer: KEY, windows: "10.0\njane", build: "x/../jane", userAgent: `${CHROME} jane`, error });
      expect(lying, error).not.toMatch(/jane|Jane|Users|0123456789abcdef|\\/);
      expect(lying).toContain("Canal: not connected");
      expect(lying).toContain("Web app: unknown");
    }
  });

  it("takes the last error that was noted, scrubbed on the way in", () => {
    expect(details({ canal: null, build: "dev", userAgent: CHROME })).toContain("Last error: none");
    noteError(String.raw`could not load C:\Users\jane\x.dll`);
    noteError("");
    expect(lastError()).toBe("could not load [path]");
    expect(details({ canal: null, build: "dev", userAgent: CHROME })).toContain("Last error: could not load [path]");
    noteError("Could not reach Canal.");
    expect(lastError()).toBe("Could not reach Canal.");
  });
});
