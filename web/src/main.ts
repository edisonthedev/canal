import { mount } from "svelte";
import "./app.css";
import App from "./App.svelte";

const target = document.getElementById("app");
if (!target) throw new Error("#app is missing from index.html");
// Another site must not be able to show this page inside its own and lay things over it. A meta
// tag cannot forbid framing, so the page declines to start.
if (window.top !== window.self) {
  target.textContent = "Open Canal in its own tab.";
} else {
  mount(App, { target });
  if (import.meta.env.PROD && "serviceWorker" in navigator) {
    // Only a convenience: without it the app just needs a connection to open.
    navigator.serviceWorker.register("./sw.js").catch(() => {});
  }
}
