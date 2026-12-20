/**
 * What the About card shows and "Copy details" copies. Only version numbers and the last error,
 * and the error is scrubbed first: a bug report must not carry a folder, a user name or a key.
 */

/** Where "Changelog" goes. */
export const CHANGELOG = "https://github.com/edisonthedev/canal/blob/main/CHANGELOG.md";
/** The bug report form, which asks for what "Copy details" puts on the clipboard. */
export const REPORT = "https://github.com/edisonthedev/canal/issues/new?template=bug_report.yml";

/** The commit this copy of the app was built from, set by the build (`vite.config.ts`). */
export const BUILD = typeof __APP_BUILD__ === "string" ? __APP_BUILD__ : "dev";

const VERSION = /^\d{1,9}(?:\.\d{1,9}){0,3}$/;
const COMMIT = /^(?:[0-9a-f]{7,12}|dev)$/;
const ERROR_LENGTH = 200;

/** A version number, or nothing: whatever else arrives in its place is never shown or copied. */
export function plainVersion(value: unknown): string | null {
  return typeof value === "string" && value.length <= 24 && VERSION.test(value) ? value : null;
}

/** "Chrome 131", from the user agent's major version. Nothing else of it is kept. */
export function browserName(userAgent: string): string {
  const edge = /\bEdg\/(\d{1,4})\b/.exec(userAgent);
  if (edge) return `Edge ${edge[1]}`;
  const chrome = /\bChrome\/(\d{1,4})\b/.exec(userAgent);
  return chrome ? `Chrome ${chrome[1]}` : "unknown browser";
}

/**
 * Takes out what a bug report must not hold: folders (the Windows user's name is in them), and
 * anything that looks like a key or token. A name that stands alone in a message cannot be told
 * from any other word, so Canal's own messages are kept free of them at the source.
 */
export function scrub(text: string): string {
  const clean = text
    // A user's folder, whose name may hold spaces.
    .replace(/[A-Za-z]:[\\/]+(?:Users|Documents and Settings)[\\/]+[^\\/\r\n"'<>|]*(?:[\\/]\S*)?/gi, "[path]")
    .replace(/[A-Za-z]:[\\/]\S*/g, "[path]")
    .replace(/file:\/\/\S*/gi, "[path]")
    // Anything else with a backslash in it: \\server\share, \Users\name.
    .replace(/\S*\\\S*/g, "[path]")
    .replace(/(?<![\w:/.])\/(?:[\w.~@-]+\/)+[\w.~@-]*/g, "[path]")
    // Pairing keys and tickets are 32 hex digits; nothing as long as that is a word.
    .replace(/\b[0-9a-f]{16,}\b/gi, "[key]")
    .replace(/\b[\w-]{24,}\b/g, "[key]")
    .replace(/\s+/g, " ")
    .trim();
  return clean.length > ERROR_LENGTH ? `${clean.slice(0, ERROR_LENGTH - 1)}…` : clean;
}

let last = "";

/** Remembers what last went wrong, scrubbed, for the details. Nothing is stored anywhere. */
export function noteError(text: string): void {
  const clean = scrub(text);
  if (clean) last = clean;
}

export const lastError = (): string => last;

/** For tests. */
export const forgetError = (): void => {
  last = "";
};

export interface Facts {
  /** `null` when not connected; the other Canal facts are then not known either. */
  canal: string | null;
  razer?: string | null;
  windows?: string | null;
  build?: string;
  userAgent?: string;
  error?: string;
}

/** The text "Copy details" puts on the clipboard. A fact that is not known is left out. */
export function details(facts: Facts): string {
  const canal = plainVersion(facts.canal);
  const razer = plainVersion(facts.razer);
  const windows = plainVersion(facts.windows);
  const build = COMMIT.test(facts.build ?? BUILD) ? (facts.build ?? BUILD) : "unknown";
  const lines = [
    `Canal: ${canal ?? "not connected"}`,
    `Web app: ${build}`,
    ...(razer ? [`Razer library: ${razer}`] : []),
    ...(windows ? [`Windows: ${windows}`] : []),
    `Browser: ${browserName(facts.userAgent ?? navigator.userAgent)}`,
    `Last error: ${scrub(facts.error ?? lastError()) || "none"}`,
  ];
  return lines.join("\n");
}
