<script lang="ts">
  import { onMount, tick, untrack } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade, fly } from "svelte/transition";
  import { CANAL, CanalClient, NotPaired, PairingError, isReachable, pair, type Battery, type PairingFailure } from "./lib/canal";
  import Control from "./lib/Control.svelte";
  import { Headset, type Bridge } from "./lib/headset.svelte.js";
  import Icon from "./lib/Icon.svelte";
  import { arrange, sectionKey } from "./lib/layout";
  import { PARTS } from "./lib/parts";
  import Profiles from "./lib/Profiles.svelte";
  import Stage from "./lib/Stage.svelte";
  import { DOWNLOAD, LATEST, isOlder } from "./lib/version";
  import { activeEffects } from "./scene/effects-map";
  import type { Part } from "./scene/motion";
  import { forgetToken, rememberToken, savedToken } from "./lib/remember";

  type Session = Bridge & { unpair(): Promise<void>; stop(): Promise<void> };

  const INSTALL = "https://github.com/edisonthedev/canal#install";

  const WHY: Record<PairingFailure, string> = {
    blocked: "Your browser blocked the pairing window. Allow pop-ups for this site and try again.",
    cancelled: "You cancelled. Nothing was shared.",
    closed: "The pairing window was closed before you allowed it.",
    unreachable: "Canal did not answer. Check that it is installed and running, and that your browser may reach your local network.",
  };

  let client: Session | null = null;
  let headset = $state.raw<Headset | null>(null);
  let message = $state("");
  let busy = $state(false);
  let open = $state<Part | null>(null);
  let pulses = $state(0);
  let flat = $state(false);
  /** Set while the pairing window is open, to be able to give up on it. */
  let pairing = $state.raw<AbortController | null>(null);
  let width = $state(1200);
  let spatialBefore = false;

  /** The headset is drawn only when there is one to control; otherwise the power sign says why not. */
  const screen = $derived(!headset ? "disconnected" : !headset.reachable ? "unreachable" : headset.present === null ? "checking" : headset.present ? "ready" : "off");
  const outdated = $derived(!!headset?.version && isOlder(headset.version, LATEST));
  const current = $derived(PARTS.find((p) => p.part === open));
  const sections = $derived(headset && current ? arrange(headset.controls.filter((control) => control.group === current.group)) : []);
  const effects = $derived(headset ? activeEffects(headset.values) : []);
  const soundMuted = $derived(headset?.values.mute === true);
  const micMuted = $derived(headset?.values.mic_mute === true);
  const move = $derived(prefersReducedMotion.current ? 0 : 1);
  const receiverMissing = $derived(!!headset?.battery && "error" in headset.battery && /receiver not found/i.test(headset.battery.error));
  // When nothing in a menu could be read, and all for one reason, say it once instead of on every row.
  const fault = $derived.by(() => {
    if (!headset || !current) return "";
    const mine = headset.controls.filter((control) => control.group === current.group);
    const reason = headset.errors[mine[0]?.id ?? ""];
    return reason && mine.every((control) => headset!.errors[control.id] === reason) ? reason : "";
  });
  // Move the headset out from under the panel: left beside it, or up above it on a phone.
  const narrow = $derived(width <= 820);
  const shiftX = $derived(open && !narrow ? Math.min(432, width * 0.46) / width / 2 : 0);
  const shiftY = $derived(open && narrow ? 0.23 : 0);

  // Watch for the headset being switched off or on: sooner while it is being waited for. Nothing is
  // asked while the page is out of sight.
  $effect(() => {
    const watched = headset;
    if (!watched) return;
    let timer: ReturnType<typeof setTimeout>;
    let stopped = false;
    const wait = () => {
      timer = setTimeout(async () => {
        if (!document.hidden) await watched.check();
        if (!stopped) wait();
      }, untrack(() => (watched.present && watched.reachable ? 10_000 : 4_000)));
    };
    wait();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  });

  // A panel has nothing to act on once the headset is gone, and the picture gets another try.
  $effect(() => {
    if (screen !== "ready") {
      open = null;
      flat = false;
    }
  });

  // A note about something that went wrong while connected does not need to stay for good.
  $effect(() => {
    if (!message || !headset) return;
    const timer = setTimeout(() => (message = ""), 8_000);
    return () => clearTimeout(timer);
  });

  // A ring of sound leaves the cups when spatial audio comes on.
  $effect(() => {
    const spatial = headset?.values.spatial === true;
    if (spatial && !spatialBefore) untrack(() => pulses++);
    spatialBefore = spatial;
  });

  onMount(async () => {
    // Design work without a bridge: only exists in the development server.
    if (import.meta.env.DEV && new URLSearchParams(location.search).has("demo")) {
      const { demoSession } = await import("./dev/demo");
      await attach(demoSession());
      return;
    }
    // Reloading the tab does not end the pairing.
    const token = savedToken();
    if (token) await run(() => attach(new CanalClient(token)));
  });

  function explain(error: unknown): string {
    if (error instanceof PairingError) return WHY[error.reason];
    if (error instanceof NotPaired) return "Canal was restarted, or paired again elsewhere. Connect again.";
    return "Could not reach Canal. Check that it is still running.";
  }

  function describe(battery: Battery): { text: string; percent: number | null; charging: boolean } {
    if ("error" in battery) return { text: "No battery reading", percent: null, charging: false };
    if (!battery.connected) return { text: "Headset off", percent: null, charging: false };
    return { text: battery.percent === null ? "?" : `${battery.percent}%`, percent: battery.percent, charging: battery.charge.startsWith("charg") };
  }

  function forget() {
    forgetToken();
    headset?.close();
    headset = null;
    client = null;
    open = null;
  }

  function fail(error: unknown) {
    if (error instanceof NotPaired) forget();
    message = explain(error);
  }

  async function attach(session: Session) {
    client = session;
    headset = new Headset(session, fail);
    await headset.refresh();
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
      pairing = new AbortController();
      let token: string;
      try {
        token = await pair(window, isReachable, CANAL, pairing.signal);
      } finally {
        pairing = null;
      }
      rememberToken(token);
      await attach(new CanalClient(token));
    });

  const refresh = () => run(async () => headset?.refresh());

  const disconnect = () =>
    run(async () => {
      const leaving = client;
      forget();
      // If Canal is already gone, so is the pairing: nothing to report.
      await leaving?.unpair().catch(() => {});
    });

  const stop = () =>
    run(async () => {
      await client?.stop();
      forget();
      message = "Canal is stopped.";
    });

  /** The link itself does the starting; the browser asks first. */
  function starting() {
    message = headset ? "If your browser asks, choose to open Canal." : "If your browser asks, choose to open Canal, then press Connect.";
  }

  // No menu opens while a profile is on its way: nothing in it could be changed yet.
  const toggle = (part: Part) => {
    if (!headset?.applying) open = open === part ? null : part;
  };

  let panel = $state<HTMLElement>();

  /** Closing from inside the panel hands the keyboard back to the marker that opened it. */
  async function close() {
    const part = open;
    const inside = panel?.contains(document.activeElement);
    open = null;
    if (!inside) return;
    await tick();
    document.querySelector<HTMLElement>(`.marker[data-part="${part}"]`)?.focus({ preventScroll: true });
  }

  function keys(event: KeyboardEvent) {
    // Escape closes the menu first, if it is up.
    if (event.key === "Escape" && !event.defaultPrevented && open && !document.querySelector(".leave:popover-open")) void close();
  }
</script>

<svelte:window bind:innerWidth={width} onkeydown={keys} />
<svelte:document onvisibilitychange={() => !document.hidden && headset?.wake()} />

<div class="app">
  {#if screen === "ready"}
    <div transition:fade={{ duration: 400 * move }}>
      <Stage view={open ?? "home"} {shiftX} {shiftY} {effects} {soundMuted} {micMuted} {pulses} onpick={toggle} onfail={() => (flat = true)} />
    </div>
  {/if}

  <header>
    <span class="brand">canal</span>
    {#if headset}
      <div class="actions" in:fade={{ duration: 300 * move }}>
        {#if headset.battery && screen === "ready"}
          {@const battery = describe(headset.battery)}
          <span class="battery" class:low={battery.percent !== null && battery.percent <= 15} title="Headset battery">
            {#if battery.charging}<Icon name="bolt" />{/if}
            {#if battery.percent !== null}
              <span class="cell"><span style:width="{battery.percent}%"></span></span>
            {/if}
            {battery.text}
          </span>
        {/if}
        <button type="button" class="icon" class:spinning={headset.reading} onclick={refresh} disabled={busy || headset.reading || headset.applying} aria-label="Read the headset again" title="Refresh">
          <Icon name="refresh" />
        </button>
        <button type="button" class="icon" popovertarget="leave" aria-label="Disconnect or stop Canal" title="Disconnect or stop">
          <Icon name="exit" />
        </button>
        <div id="leave" class="leave" popover="auto">
          <button type="button" popovertarget="leave" popovertargetaction="hide" onclick={disconnect} disabled={busy}>
            <Icon name="exit" />
            <span>Disconnect<small>Canal keeps running</small></span>
          </button>
          <button type="button" popovertarget="leave" popovertargetaction="hide" onclick={stop} disabled={busy}>
            <Icon name="power" />
            <span>Stop Canal<small>Closes it on this computer</small></span>
          </button>
        </div>
      </div>
    {/if}
  </header>

  {#if screen !== "ready"}
    <section class="absent" in:fade={{ duration: 400 * move }}>
      <span class="power" class:checking={screen === "checking"}><Icon name="power" size={56} /></span>
      <div class="below">
        {#if screen === "disconnected"}
          <button type="button" class="primary" onclick={connect} disabled={busy}>{pairing ? "Allow it in the window…" : busy ? "Connecting…" : "Connect"}</button>
          {#if pairing}
            <button type="button" class="link" onclick={() => pairing?.abort()}>Cancel</button>
          {:else}
            <p>Needs <a href={INSTALL}>Canal</a> running on this computer</p>
            {#if !busy}<a class="link start" href="canal:start" onclick={starting}>Start Canal</a>{/if}
          {/if}
        {:else if screen === "off"}
          <p role="status">{receiverMissing ? "Receiver not found" : "Headset is off"}</p>
          {#if receiverMissing}<p>Plug in the headset's USB receiver</p>{/if}
        {:else if screen === "unreachable"}
          <p role="status">Canal is not answering</p>
          <p>Waiting for it to come back</p>
          <a class="link start" href="canal:start" onclick={starting}>Start Canal</a>
        {/if}
      </div>
    </section>
  {:else if flat && !open}
    <!-- Without 3D there is nothing to click on, so offer the three parts as buttons. -->
    <nav class="flat" aria-label="Controls">
      {#each PARTS as part (part.part)}
        <button type="button" onclick={() => toggle(part.part)}><Icon name={part.icon} size={26} />{part.label}</button>
      {/each}
    </nav>
  {/if}

  {#if headset && current && screen === "ready"}
    <aside bind:this={panel} class="panel" aria-label="{current.label} controls" transition:fly={{ x: narrow ? 0 : 40 * move, y: narrow ? 60 * move : 0, duration: 420 * move, easing: cubicOut }}>
      <div class="switcher">
        {#each PARTS as part (part.part)}
          <button type="button" aria-pressed={part.part === open} aria-label={part.label} title={part.label} onclick={() => (open = part.part)}>
            <Icon name={part.icon} />
          </button>
        {/each}
        <button type="button" class="shut" aria-label="Close" title="Close (Esc)" onclick={close}><Icon name="close" /></button>
      </div>

      {#if headset.held}
        <div class="holding" role="status" style:--hold="{headset.held}ms" transition:fade={{ duration: 200 * move }}>Sending to your headset. One moment.</div>
      {/if}

      {#key open}
        <div class="controls" class:held={headset.held > 0} in:fly={{ y: 12 * move, duration: 340 * move, easing: cubicOut }}>
          {#if fault}
            <div class="card fault" role="alert">
              <p>These settings could not be read.</p>
              <p>{fault}</p>
            </div>
          {/if}
          {#each fault ? [] : sections as section (sectionKey(section))}
            <div class="card">
              {#if headset.battery === null}
                <div class="skeleton" aria-hidden="true"></div>
              {:else if section.kind === "level"}
                <div class="level">
                  {#if section.mute}<Control control={section.mute} {headset} variant="mute" />{/if}
                  <div class="grow"><Control control={section.level} {headset} variant="nested" /></div>
                </div>
              {:else if section.kind === "feature"}
                <Control control={section.toggle} {headset} />
                {#if section.amount}
                  <div class="reveal" class:shown={headset.values[section.toggle.id] === true} inert={headset.values[section.toggle.id] !== true}>
                    <div><Control control={section.amount} {headset} variant="nested" /></div>
                  </div>
                {/if}
              {:else if section.kind === "equalizer"}
                <div class="equalizer">
                  {#if section.toggle}
                    <Control control={section.toggle} {headset} />
                  {/if}
                  {#if section.preset}<Control control={section.preset} {headset} variant="bare" />{/if}
                  <Control control={section.bands} {headset} />
                </div>
              {:else}
                <Control control={section.control} {headset} />
              {/if}
            </div>
          {/each}
        </div>
      {/key}
    </aside>
  {/if}

  <!-- Out of the way at the foot of the page, and gone while a menu has the room. -->
  {#if headset && !open}
    <div class="dock" transition:fade={{ duration: 300 * move }}>
      {#if screen === "ready" && headset.controls.some((control) => control.profile)}
        <Profiles {headset} onnotice={(text) => (message = text)} />
      {/if}
      {#if outdated}
        <a class="update" href={DOWNLOAD} target="_blank" rel="noreferrer" title="A newer Canal is available">Update Canal</a>
      {/if}
    </div>
  {/if}

  {#if message}
    <p class="message" role="status" transition:fly={{ y: 12 * move, duration: 220 * move }}>{message}</p>
  {/if}
</div>

<style>
  .app {
    position: relative;
    height: 100vh;
    height: 100dvh;
    overflow: hidden;
    background: radial-gradient(90% 70% at 50% 45%, #12151a, var(--bg) 70%);
  }

  header {
    position: absolute;
    inset: 0 0 auto 0;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 1.1rem 1.6rem;
    /* The headset runs under the name and the battery when a menu is zoomed in: let it fade there. */
    background: linear-gradient(var(--bg) 15%, transparent);
    pointer-events: none;
  }

  header > * {
    pointer-events: auto;
  }

  .brand {
    font-size: 0.95rem;
    font-weight: 600;
    letter-spacing: 0.32em;
    text-transform: uppercase;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: 0.5rem;
  }

  .battery {
    display: inline-flex;
    align-items: center;
    gap: 0.5rem;
    margin-right: 0.5rem;
    color: var(--dim);
    font-variant-numeric: tabular-nums;
  }

  .cell {
    width: 1.8rem;
    height: 0.7rem;
    padding: 1px;
    border: 1px solid var(--line-strong);
    border-radius: 3px;
  }

  .cell span {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: 1px;
  }

  .low .cell span {
    background: var(--danger);
  }

  .icon {
    display: grid;
    place-items: center;
    width: 2.3rem;
    height: 2.3rem;
    padding: 0;
    color: var(--dim);
  }

  .spinning :global(svg) {
    animation: spin 0.9s linear infinite;
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  /* The sign stays in the middle; what can be done about it sits underneath. */
  .absent {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template-rows: 1fr auto 1fr;
    justify-items: center;
    text-align: center;
    /* It covers the whole page, and the buttons in the header are underneath. */
    pointer-events: none;
  }

  .below > * {
    pointer-events: auto;
  }

  .below {
    grid-row: 3;
    align-self: start;
    display: grid;
    justify-items: center;
    gap: 0.8rem;
    padding-top: 1.2rem;
  }

  .below p {
    margin: 0;
    font-size: 0.85rem;
    color: var(--dim);
  }

  .below a {
    color: inherit;
    text-underline-offset: 0.2em;
  }

  .below a:hover {
    color: var(--text);
  }

  .power {
    grid-row: 2;
    display: grid;
    place-items: center;
    width: 8rem;
    height: 8rem;
    color: var(--danger);
    background: radial-gradient(closest-side, color-mix(in srgb, var(--danger) 16%, transparent), transparent);
    border-radius: 50%;
    filter: drop-shadow(0 0 10px color-mix(in srgb, var(--danger) 55%, transparent));
    /* Breathes a few times to be noticed, then keeps still. */
    animation: breathe 2.6s ease-in-out 3;
  }

  .power.checking {
    color: var(--dim);
    background: none;
    filter: none;
    animation: breathe 1.4s ease-in-out infinite;
  }

  @keyframes breathe {
    50% {
      opacity: 0.55;
    }
  }

  .primary {
    padding: 0.75rem 3rem;
    font-weight: 600;
    color: #06130b;
    background: var(--accent);
    border-color: var(--accent);
    border-radius: 999px;
  }

  .primary:hover:not(:disabled) {
    background: #74dc9b;
    border-color: #74dc9b;
  }

  .primary:disabled {
    opacity: 0.6;
  }

  .link {
    padding: 0.2rem 0.8rem;
    font-size: 0.85rem;
    color: var(--dim);
    border: 0;
  }

  .below a.start {
    color: var(--dim);
    border-radius: 10px;
    text-decoration: none;
    transition: color 0.18s ease, background 0.18s ease;
  }

  .below a.start:hover {
    color: var(--text);
    background: rgb(255 255 255 / 5%);
  }

  .leave {
    position: fixed;
    inset: 3.8rem 1.6rem auto auto;
    margin: 0;
    padding: 0.3rem;
    min-width: 15rem;
    color: var(--text);
    background: var(--surface);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    box-shadow: 0 0.8rem 2.4rem rgb(0 0 0 / 45%);
    opacity: 0;
    translate: 0 -0.3rem;
    transition:
      opacity 0.16s ease,
      translate 0.16s ease,
      overlay 0.16s allow-discrete,
      display 0.16s allow-discrete;
  }

  .leave:popover-open {
    opacity: 1;
    translate: 0 0;
  }

  @starting-style {
    .leave:popover-open {
      opacity: 0;
      translate: 0 -0.3rem;
    }
  }

  .leave button {
    display: flex;
    align-items: center;
    gap: 0.75rem;
    width: 100%;
    padding: 0.55rem 0.75rem;
    text-align: left;
    border: 0;
  }

  .leave small {
    display: block;
    font-size: 0.78rem;
    color: var(--dim);
  }

  @media (prefers-reduced-motion: reduce) {
    .leave {
      transition: none;
    }
  }

  .fault p {
    margin: 0;
  }

  .fault p + p {
    margin-top: 0.4rem;
    font-size: 0.8rem;
    color: var(--dim);
    overflow-wrap: anywhere;
  }

  .flat {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 1rem;
  }

  .flat button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.6rem;
    width: 7rem;
    padding: 1.4rem 0;
  }

  .panel {
    position: absolute;
    top: 4.8rem;
    right: clamp(0.75rem, 2.5vw, 2.5rem);
    bottom: 1rem;
    display: flex;
    flex-direction: column;
    width: min(27rem, 46vw);
  }

  .switcher {
    display: flex;
    gap: 0.25rem;
    padding: 0.25rem;
    background: rgb(17 19 22 / 92%);
    border: 1px solid var(--line);
    border-radius: 999px;
  }

  .switcher button {
    display: grid;
    flex: 1;
    place-items: center;
    height: 2.2rem;
    padding: 0;
    color: var(--dim);
    border: 0;
    border-radius: 999px;
  }

  .switcher button[aria-pressed="true"] {
    color: var(--accent);
    background: var(--surface-2);
    box-shadow: inset 0 0 0 1px var(--line-strong);
  }

  .switcher .shut {
    flex: 0 0 2.6rem;
  }

  .controls {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    padding: 0.6rem 0 1.4rem;
    scrollbar-width: none;
    /* Cards slide out of sight instead of being cut off. */
    mask-image: linear-gradient(transparent, #000 0.6rem, #000 calc(100% - 1.4rem), transparent);
  }

  /* Shown only to someone who has pushed Canal to its limit: the controls drain of colour until
     it takes changes again, and the line under the words runs down the time left. */
  .holding {
    position: relative;
    overflow: hidden;
    margin-top: 0.6rem;
    padding: 0.6rem 1rem;
    font-size: 0.85rem;
    text-align: center;
    background: var(--surface-2);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
  }

  .holding::after {
    content: "";
    position: absolute;
    inset: auto 0 0;
    height: 2px;
    background: var(--accent);
    transform-origin: left;
    animation: run-down var(--hold) linear forwards;
  }

  @keyframes run-down {
    to {
      transform: scaleX(0);
    }
  }

  /* What is in the cards fades, not the cards: they stay solid over the headset behind them. */
  .card > :global(*) {
    transition:
      filter 0.35s ease,
      opacity 0.35s ease;
  }

  .held .card > :global(*) {
    filter: saturate(0.1);
    opacity: 0.55;
  }

  .card {
    padding: 0.8rem 1rem;
    margin-bottom: 0.5rem;
    background: rgb(17 19 22 / 92%);
    border: 1px solid var(--line);
    border-radius: var(--radius);
  }

  /* The preset list opens over the equalizer below it. */
  .card:has(.equalizer) {
    position: relative;
    z-index: 2;
  }

  .level {
    display: flex;
    align-items: center;
    gap: 0.9rem;
  }

  .grow {
    flex: 1;
    min-width: 0;
  }

  /* A level slides open under its switch when the switch is on. */
  .reveal {
    display: grid;
    grid-template-rows: 0fr;
    opacity: 0;
    transition:
      grid-template-rows 0.32s cubic-bezier(0.3, 0.7, 0.3, 1),
      opacity 0.22s ease;
  }

  .reveal > div {
    overflow: hidden;
    min-height: 0;
  }

  .reveal.shown {
    grid-template-rows: 1fr;
    opacity: 1;
  }

  .equalizer {
    display: grid;
    gap: 0.8rem;
  }

  .skeleton {
    height: 1.45rem;
    border-radius: 6px;
    background: linear-gradient(90deg, var(--surface-2) 30%, #20242a 50%, var(--surface-2) 70%) 0 0 / 300% 100%;
    animation: shimmer 1.3s linear infinite;
  }

  @keyframes shimmer {
    to {
      background-position: -150% 0;
    }
  }

  .dock {
    position: absolute;
    /* Rounded to whole pixels, or what is inside lands between two and blurs. */
    bottom: 16px;
    left: round(down, 50%, 1px);
    translate: round(down, -50%, 1px) 0;
    display: grid;
    justify-items: center;
    gap: 0.5rem;
    width: max-content;
    max-width: calc(100% - 24px);
    pointer-events: none;
  }

  .dock > :global(*) {
    pointer-events: auto;
  }

  .update {
    display: flex;
    align-items: center;
    gap: 0.5rem;
    padding: 0.35rem 0.8rem;
    font-size: 0.8rem;
    color: var(--dim);
    text-decoration: none;
    white-space: nowrap;
    border-radius: 10px;
    transition: color 0.18s ease, background 0.18s ease;
  }

  .update::before {
    content: "";
    width: 0.4rem;
    height: 0.4rem;
    background: var(--accent);
    border-radius: 50%;
  }

  .update:hover {
    color: var(--text);
    background: rgb(255 255 255 / 5%);
  }

  .message {
    position: fixed;
    top: 4.6rem;
    left: 50%;
    translate: -50% 0;
    width: max-content;
    max-width: calc(100vw - 2rem);
    margin: 0;
    padding: 0.6rem 1rem;
    background: var(--surface-2);
    border: 1px solid var(--line-strong);
    border-radius: 12px;
    z-index: 10;
  }

  @media (max-width: 820px) {
    .panel {
      top: 46%;
      right: 0.6rem;
      left: 0.6rem;
      bottom: 0;
      width: auto;
    }

    .leave {
      inset: 3.6rem 1.1rem auto auto;
    }

    header {
      padding: 1rem 1.1rem 1.5rem;
      background: linear-gradient(var(--bg) 50%, transparent);
    }
  }
</style>
