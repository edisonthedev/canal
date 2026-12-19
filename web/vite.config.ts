import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig, type Plugin } from "vite";

// The paired page is trusted with the headset's settings, so the built site may load only its own
// files and talk only to Canal. ('self' under connect-src is for fetching the headset model.)
// Added at build time: the dev server needs inline code and a socket.
const POLICY =
  "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; " +
  "connect-src 'self' http://127.0.0.1:47821; base-uri 'none'; form-action 'none'";

const contentSecurityPolicy: Plugin = {
  name: "content-security-policy",
  apply: "build",
  transformIndexHtml: () => [
    { tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: POLICY }, injectTo: "head-prepend" },
  ],
};

export default defineConfig({
  // Relative paths, so the site works under any folder (GitHub Pages serves it from /canal/).
  base: "./",
  plugins: [svelte(), contentSecurityPolicy],
  // The 3D library is one large chunk loaded after the page. `pnpm run size` holds the real budget.
  build: { chunkSizeWarningLimit: 700 },
  // The headset model is a file the page fetches, like any picture or font.
  assetsInclude: ["**/*.glb"],
  // A fixed port: Canal is started naming this exact origin.
  server: { port: 5173, strictPort: true },
  preview: { port: 5173, strictPort: true },
});
