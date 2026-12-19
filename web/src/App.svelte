<script lang="ts">
  import { CanalClient, NotPaired, PairingError, isReachable, pair, type Battery, type PairingFailure } from "./lib/canal";

  const WHY: Record<PairingFailure, string> = {
    blocked: "Your browser blocked the pairing window. Allow pop-ups for this site and try again.",
    cancelled: "You cancelled. Nothing was shared.",
    closed: "The pairing window was closed before you allowed it.",
    unreachable:
      "Canal did not answer. Check that it is running, that it was started with --allow-origin for this site, and that your browser may reach your local network.",
  };

  let client = $state.raw<CanalClient | null>(null);
  let battery = $state.raw<Battery | null>(null);
  let message = $state("");
  let busy = $state(false);
  function explain(error: unknown): string {
    if (error instanceof PairingError) return WHY[error.reason];
    if (error instanceof NotPaired) return "Canal was restarted, or paired again elsewhere. Connect again.";
    return "Could not reach Canal. Check that it is still running.";
  }

  function forget() {
    client = null;
    battery = null;
  }

  /** Runs one action at a time and turns a failure into a sentence. */
  async function run(action: () => Promise<void>) {
    busy = true;
    message = "";
    try {
      await action();
    } catch (error) {
      if (error instanceof NotPaired) forget();
      message = explain(error);
    } finally {
      busy = false;
    }
  }

  // `pair` opens its window before the first await, so it still counts as part of the click.
  const connect = () =>
    run(async () => {
      client = new CanalClient(await pair(window, isReachable));
      battery = await client.battery();
    });

  const refresh = () =>
    run(async () => {
      battery = (await client?.battery()) ?? null;
    });

  const disconnect = () =>
    run(async () => {
      try {
        await client?.unpair();
      } finally {
        forget();
      }
    });
</script>

<main>
  <h1>Canal</h1>

  {#if client}
    <p>Connected to your headset bridge.</p>
    {#if battery && "error" in battery}
      <p>Battery unavailable: {battery.error}</p>
    {:else if battery}
      <p>Battery: {battery.percent === null ? "unknown" : `${battery.percent}%`} ({battery.charge})</p>
    {/if}
    <button type="button" onclick={refresh} disabled={busy}>Refresh</button>
    <button type="button" onclick={disconnect} disabled={busy}>Disconnect</button>
  {:else}
    <p>Connect to the Canal bridge running on this computer.</p>
    <button type="button" onclick={connect} disabled={busy}>{busy ? "Waiting for you to allow it..." : "Connect"}</button>
  {/if}

  <p role="status">{message}</p>
</main>

<style>
  main {
    max-width: 32rem;
    margin: 3rem auto;
    padding: 0 1rem;
    font: 1rem/1.6 system-ui, "Segoe UI", sans-serif;
  }

  button {
    font: inherit;
    padding: 0.5rem 1.25rem;
    margin-right: 0.5rem;
  }
</style>
