// Fails the build if the JavaScript the site ships grows past its budget, counted gzipped.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const BUDGET_KB = 250;
const assets = fileURLToPath(new URL("../dist/assets/", import.meta.url));

const files = readdirSync(assets).filter((name) => name.endsWith(".js"));
if (files.length === 0) throw new Error("no built JavaScript found: run the build first");

const bytes = files.reduce((total, name) => total + gzipSync(readFileSync(join(assets, name))).length, 0);
const kb = bytes / 1024;
console.log(`JavaScript: ${kb.toFixed(1)} KB gzipped across ${files.length} file(s), budget ${BUDGET_KB} KB`);
if (kb > BUDGET_KB) {
  console.error("Over budget.");
  process.exit(1);
}
