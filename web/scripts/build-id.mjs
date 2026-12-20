// The commit the app is built from, for the About card. "dev" when git is not there.
import { execFileSync } from "node:child_process";

export function buildId() {
  try {
    const id = execFileSync("git", ["rev-parse", "--short=7", "HEAD"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    return /^[0-9a-f]{7}$/.test(id) ? id : "dev";
  } catch {
    return "dev";
  }
}
