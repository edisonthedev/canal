<script lang="ts">
  import { CanalClient, NotPaired, PairingError, isReachable, pair, type Battery, type PairingFailure } from "./lib/canal";
  import Control from "./lib/Control.svelte";
  import { Headset } from "./lib/headset.svelte.js";

  const WHY: Record<PairingFailure, string> = {
    blocked: "Your browser blocked the pairing window. Allow pop-ups for this site and try again.",
    cancelled: "You cancelled. Nothing was shared.",
    closed: "The pairing window was closed before you allowed it.",
    unreachable:
      "Canal did not answer. Check that it is running, that it was started with --allow-origin for this site, and that your browser may reach your local network.",
  };

  let client: CanalClient | null = null;
  let headset = $state.raw<Headset | null>(null);
  let message = $state("");
  let busy = $state(false);

  const groups = $derived(headset ? [...new Set(headset.controls.map((control) => control.group))] : []);

  function explain(error: unknown): string {
    if (error instanceof PairingError) return WHY[error.reason];
    if (error instanceof NotPaired) return "Canal was restarted, or paired again elsewhere. Connect again.";
    return "Could not reach Canal. Check that it is still running.";
  }

  function describe(battery: Battery | null): string {
    if (!battery) return "Battery: reading...";
    if ("error" in battery) return `Battery unavailable: ${battery.error}`;
    if (!battery.connected) return "The headset is off or asleep.";
    return `Battery: ${battery.percent === null ? "unknown" : `${battery.percent}%`} (${battery.charge})`;
  }

  function forget() {
    headset?.close();
    headset = null;
    client = null;
  }

  function fail(error: unknown) {
    if (error instanceof NotPaired) forget();
    message = explain(error);
  }

  /** Runs one action at a time and turns a failure into a sentence. */
  async function run(action: () => Promise<void>) {
    busy = true;
    message = "";
    try {
      await action();
    } catch (error) {
      fail(error);
    } finally {
      busy = false;
    }
  }

  // `pair` opens its window before the first await, so it still counts as part of the click.
  const connect = () =>
    run(async () => {
      client = new CanalClient(await pair(window, isReachable));
      headset = new Headset(client, fail);
      await headset.refresh();
    });

  const refresh = () => run(async () => headset?.refresh());

  const disconnect = () =>
    run(async () => {
      const leaving = client;
      forget();
      await leaving?.unpair();
    });
</script>

<main>
  <h1>Canal</h1>

  {#if headset}
    <p>{describe(headset.battery)}</p>
    <button type="button" onclick={refresh} disabled={busy || headset.reading}>{headset.reading ? "Reading..." : "Refresh"}</button>
    <button type="button" onclick={disconnect}>Disconnect</button>

    {#each groups as group (group)}
      <section>
        <h2>{group}</h2>
        {#each headset.controls.filter((control) => control.group === group) as control (control.id)}
          <Control {control} {headset} />
        {/each}
      </section>
    {/each}
  {:else}
    <p>Connect to the Canal bridge running on this computer.</p>
    <button type="button" onclick={connect} disabled={busy}>{busy ? "Waiting for you to allow it..." : "Connect"}</button>
  {/if}

  <p role="status">{message}</p>
</main>

<style>
  :global(:root) {
    color-scheme: dark light;
  }

  main {
    max-width: 40rem;
    margin: 2rem auto;
    padding: 0 1rem;
    font: 1rem/1.6 system-ui, "Segoe UI", sans-serif;
  }

  h2 {
    font-size: 1.1rem;
    margin: 1.5rem 0 0.25rem;
  }

  button {
    font: inherit;
    padding: 0.35rem 1rem;
    margin-right: 0.5rem;
  }
</style>
