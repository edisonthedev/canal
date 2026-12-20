/** Telling an old Canal from a current one. The web app updates itself; an installed Canal does not. */

/**
 * The newest Canal that can be downloaded. Raising it tells everyone on an older one to update, so
 * raise it only after that release is published.
 */
export const LATEST = "0.10.0";

/** Canal 0.9.0 does not say what it is, so one that says nothing is taken to be that. */
export const UNREPORTED = "0.9.0";

export const DOWNLOAD = "https://github.com/edisonthedev/canal/releases/latest";

const parts = (version: string) => /^(\d+)\.(\d+)\.(\d+)$/.exec(version)?.slice(1).map(Number);

/** True if `version` came before `than`. Anything that is not `x.y.z` is never called old. */
export function isOlder(version: string, than: string): boolean {
  const a = parts(version);
  const b = parts(than);
  if (!a || !b) return false;
  const differs = a.findIndex((part, i) => part !== b[i]);
  return differs >= 0 && a[differs]! < b[differs]!;
}
