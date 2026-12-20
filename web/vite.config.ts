import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig, type Plugin } from "vite";
import { buildId } from "./scripts/build-id.mjs";

// The paired page is trusted with the headset's settings, so the built site may load only its own
// files and talk only to Canal. ('self' under connect-src is for fetching the headset model.)
// Added at build time: the dev server needs inline code and a socket.
const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; " +
  "connect-src 'self' http://127.0.0.1:47821; worker-src 'self'; base-uri 'none'; form-action 'none'";

const contentSecurityPolicy: Plugin = {
  name: "content-security-policy",
  apply: "build",
  transformIndexHtml: () => [
    { tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: POLICY }, injectTo: "head-prepend" },
  ],
};

// Canal is on this computer, so the app should open without the internet too. This writes a small
// service worker that keeps the app's own files. The page itself is always asked for first, so a
// new version is picked up as soon as there is a connection. Requests to Canal go to another
// origin and are never touched.
const offline: Plugin = {
  name: "offline",
  apply: "build",
  enforce: "post",
  generateBundle(_, bundle) {
    const files = ["./", "favicon.svg", ...Object.keys(bundle).filter((file) => file !== "index.html")];
    const page = bundle["index.html"];
    // Changes whenever any file does: the other names carry their own content hashes.
    let version = 2166136261;
    for (const char of files.join() + (page?.type === "asset" ? String(page.source) : "")) {
      version = Math.imul(version ^ char.charCodeAt(0), 16777619) >>> 0;
    }
    this.emitFile({ type: "asset", fileName: "sw.js", source: worker(`canal-${version.toString(36)}`, files) });
  },
};

const worker = (cache: string, files: string[]) => `// Written by the build: see vite.config.ts.
const CACHE = ${JSON.stringify(cache)};
const FILES = ${JSON.stringify(files)};

self.addEventListener("install", (event) => {
  event.waitUntil(caches.open(CACHE).then((cache) => cache.addAll(FILES)));
});

self.addEventListener("activate", (event) => {
  event.waitUntil(
    caches.keys().then((names) => Promise.all(names.filter((name) => name.startsWith("canal-") && name !== CACHE).map((name) => caches.delete(name)))),
  );
});

self.addEventListener("fetch", (event) => {
  const { request } = event;
  if (request.method !== "GET" || !request.url.startsWith(self.registration.scope)) return;
  const fromCache = (key) => caches.open(CACHE).then((cache) => cache.match(key, { ignoreVary: true }));
  if (request.mode === "navigate") {
    event.respondWith(fetch(request).catch(async () => (await fromCache("./")) ?? Response.error()));
  } else {
    event.respondWith(fromCache(request).then((hit) => hit ?? fetch(request)));
  }
});
`;

export default defineConfig({
  // Relative paths, so the site works under any folder (GitHub Pages serves it from /canal/).
  base: "./",
  // What the About card calls the web app's version: the commit it was built from. The app updates
  // for everyone on each merge, so a number kept by hand would only drift.
  define: { __APP_BUILD__: JSON.stringify(buildId()) },
  plugins: [svelte(), contentSecurityPolicy, offline],
  // The 3D library is one large chunk loaded after the page. `pnpm run size` holds the real budget.
  build: { chunkSizeWarningLimit: 700 },
  // The headset model is a file the page fetches, like any picture or font.
  assetsInclude: ["**/*.glb"],
  // A fixed port: Canal is started naming this exact origin.
  server: { port: 5173, strictPort: true },
  preview: { port: 5173, strictPort: true },
});
