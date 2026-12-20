<script lang="ts">
  import { prefersReducedMotion } from "svelte/motion";
  import { BUILD, CHANGELOG, REPORT, details, plainVersion } from "./about";
  import type { Headset } from "./headset.svelte.js";

  let { headset }: { headset: Headset | null } = $props();

  /** Counts openings, so that each one starts its own ripple. */
  let rippled = $state(0);
  let shown = $state(false);
  let copied = $state<"" | "yes" | "no">("");
  let timer: ReturnType<typeof setTimeout> | undefined;

  // Without a headset read there is no Canal version to give. An old Canal gives no Razer or
  // Windows version, and those lines are simply left out.
  const canal = $derived(plainVersion(headset?.version));

  async function copy(): Promise<boolean> {
    try {
      await navigator.clipboard.writeText(details({ canal, razer: headset?.razer, windows: headset?.windows }));
      return true;
    } catch {
      return false;
    }
  }

  async function copyDetails() {
    copied = (await copy()) ? "yes" : "no";
    clearTimeout(timer);
    timer = setTimeout(() => (copied = ""), 1800);
  }

  function toggled(event: ToggleEvent) {
    shown = event.newState === "open";
    if (shown && !prefersReducedMotion.current) rippled++;
  }
</script>

<span class="mark">
  <button type="button" class="brand" class:on={shown} popovertarget="about" aria-label="About Canal">canal</button>
  {#key rippled}
    {#if rippled}
      <span class="waves" aria-hidden="true"><i style="--n: 0"></i><i style="--n: 1"></i><i style="--n: 2"></i></span>
    {/if}
  {/key}
</span>

<div id="about" class="about" popover="auto" ontoggle={toggled} role="dialog" aria-label="About Canal">
  <dl>
    {#if canal}
      <div><dt>Canal</dt><dd>{canal}</dd></div>
    {/if}
    <div><dt>Web app</dt><dd>{BUILD}</dd></div>
  </dl>
  <a class="changes" href={CHANGELOG} target="_blank" rel="noreferrer">Changelog</a>
  <div class="row">
    <a class="button" href={REPORT} target="_blank" rel="noreferrer" onclick={() => void copy()} title="Opens GitHub, with the details copied for you to paste">Report a bug</a>
    <button type="button" onclick={copyDetails} aria-live="polite">{copied === "yes" ? "Copied" : copied === "no" ? "Could not copy" : "Copy details"}</button>
  </div>
</div>

<style>
  .mark {
    position: relative;
    display: inline-flex;
    /* The header lets clicks through to the headset and turns them back on for its own children, but
       that rule is scoped to the app and does not reach this component. */
    pointer-events: auto;
  }

  .brand {
    padding: 0.2rem 0.5rem;
    margin: -0.2rem -0.5rem;
    font-size: 0.95rem;
    font-weight: 600;
    letter-spacing: 0.32em;
    text-transform: uppercase;
    border: 0;
    border-radius: 8px;
    transition: color 0.3s ease;
  }

  .brand:hover:not(:disabled) {
    background: none;
    color: var(--accent);
  }

  .brand.on {
    color: var(--accent);
  }

  /* A sound wave leaving the name: rings that open out one after another and fade. */
  .waves {
    position: absolute;
    inset: 50% auto auto 50%;
    pointer-events: none;
  }

  .waves i {
    position: absolute;
    inset: -22rem auto auto -22rem;
    width: 44rem;
    height: 44rem;
    border: 1.5px solid color-mix(in srgb, var(--accent) 70%, transparent);
    border-radius: 50%;
    opacity: 0;
    animation: wave 2s cubic-bezier(0.2, 0.5, 0.3, 1) calc(var(--n) * 200ms) both;
  }

  @keyframes wave {
    from {
      scale: 0.03;
      opacity: 0.9;
    }

    45% {
      opacity: 0.55;
    }

    to {
      scale: 1;
      opacity: 0;
    }
  }

  .about {
    position: fixed;
    inset: 3.8rem auto auto 1.6rem;
    margin: 0;
    padding: 0.9rem 1rem 1rem;
    width: min(16rem, calc(100vw - 2.2rem));
    color: var(--text);
    background: var(--surface);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    box-shadow: 0 0.8rem 2.4rem rgb(0 0 0 / 45%);
    /* It is drawn above the page but still sits inside the header in the markup, and inherits its
       "no clicks" from there. */
    pointer-events: auto;
    opacity: 0;
    translate: 0 -0.3rem;
    transition:
      opacity 0.18s ease,
      translate 0.18s ease,
      overlay 0.18s allow-discrete,
      display 0.18s allow-discrete;
  }

  .about:popover-open {
    opacity: 1;
    translate: 0 0;
  }

  @starting-style {
    .about:popover-open {
      opacity: 0;
      translate: 0 -0.3rem;
    }
  }

  dl {
    display: grid;
    gap: 0.35rem;
    margin: 0 0 0.8rem;
  }

  dl div {
    display: flex;
    justify-content: space-between;
    gap: 1rem;
  }

  dt {
    color: var(--dim);
  }

  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .changes {
    display: inline-block;
    margin-bottom: 0.8rem;
    font-size: 0.85rem;
    color: var(--dim);
    text-underline-offset: 0.2em;
    transition: color 0.18s ease;
  }

  .changes:hover {
    color: var(--text);
  }

  .row {
    display: flex;
    gap: 0.5rem;
  }

  .row > * {
    flex: 1;
    padding: 0.45rem 0.4rem;
    font-size: 0.85rem;
    text-align: center;
    white-space: nowrap;
  }

  /* The link looks like the button beside it. */
  .button {
    color: var(--text);
    text-decoration: none;
    border: 1px solid var(--line-strong);
    border-radius: 10px;
    transition:
      background 0.18s ease,
      border-color 0.18s ease;
  }

  .button:hover {
    background: rgb(255 255 255 / 5%);
    border-color: #3a414b;
  }

  @media (max-width: 820px) {
    .about {
      inset: 3.6rem auto auto 1.1rem;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    .about {
      transition: none;
    }
  }
</style>
