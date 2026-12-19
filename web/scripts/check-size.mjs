// Fails the build if what the site ships grows past its budget: the JavaScript counted gzipped,
// the headset model as the file it is.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const BUDGET_KB = 250;
const MODEL_BUDGET_KB = 1536;
const assets = fileURLToPath(new URL("../dist/assets/", import.meta.url));

const files = readdirSync(assets).filter((name) => name.endsWith(".js"));
if (files.length === 0) throw new Error("no built JavaScript found: run the build first");

const bytes = files.reduce((total, name) => total + gzipSync(readFileSync(join(assets, name))).length, 0);
const kb = bytes / 1024;
console.log(`JavaScript: ${kb.toFixed(1)} KB gzipped across ${files.length} file(s), budget ${BUDGET_KB} KB`);
const models = readdirSync(assets).filter((name) => name.endsWith(".glb"));
const modelKb = models.reduce((total, name) => total + statSync(join(assets, name)).size, 0) / 1024;
console.log(`Model: ${modelKb.toFixed(0)} KB across ${models.length} file(s), budget ${MODEL_BUDGET_KB} KB`);

if (kb > BUDGET_KB || modelKb > MODEL_BUDGET_KB) {
  console.error("Over budget.");
  process.exit(1);
}
