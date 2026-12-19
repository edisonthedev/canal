<script lang="ts">
  import type { Control } from "./canal";
  import type { Headset } from "./headset.svelte.js";
  import Icon from "./Icon.svelte";
  import { look } from "./parts";
  import Picker from "./Picker.svelte";

  const BANDS = ["32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];
  /** Up to this many choices are shown as buttons; longer lists get a search box. */
  const FEW = 6;

  type Variant = "row" | "nested" | "mute" | "bare";
  let { control, headset, variant = "row" }: { control: Control; headset: Headset; variant?: Variant } = $props();

  const id = $derived(`control-${control.id}`);
  const value = $derived(headset.values[control.id]);
  const error = $derived(headset.errors[control.id]);
  // Locked while its own change settles, or while Canal is slowing everything down.
  const waiting = $derived(headset.waiting(control));
  const locked = $derived((headset.locked[control.id] ?? false) || waiting);
  // The ring breathes once per wait, so it slows down as the waits get longer.
  const ring = $derived(waiting ? headset.held || headset.slowed : control.settle_ms);
  const unread = $derived(value === undefined);
  const bands = $derived(Array.isArray(value) ? value : []);
  const choices = $derived.by(() => {
    const listed = control.choices ?? [];
    return typeof value === "string" && !listed.includes(value) ? [...listed, value] : listed;
  });

  // "Voice Gate threshold (dB)" shows as a value with its unit.
  const unit = $derived(/\((dB|min)\)$/.exec(control.label)?.[1] ?? "");
  const shown = $derived(look(control.id, control.label.replace(/\s*\((dB|min)\)$/, "")));
  const name = $derived(shown.name);
  // A level under its switch needs no visible name, but keeps one for screen readers.
  const on = $derived(value === true);
  const min = $derived(control.min ?? 0);
  const max = $derived(control.max ?? 100);
  const filled = $derived(typeof value === "number" ? ((value - min) / (max - min)) * 100 : 0);
  const micControl = $derived(control.id.startsWith("mic"));

  const withBand = (index: number, gain: string) => bands.map((old, i) => (i === index ? Number(gain) : old));
  const signed = (gain: number) => (gain > 0 ? `+${gain}` : `${gain}`);
</script>

<div class="control {variant}" class:unread aria-busy={locked} style:--settle="{ring}ms">
  {#if control.kind === "toggle" && variant === "mute"}
    <button
      type="button"
      class="mute"
      aria-pressed={value === true}
      aria-label={control.label}
      title={control.label}
      disabled={locked || unread}
      onclick={() => headset.change(control, value !== true)}
    >
      <Icon name={micControl ? (value === true ? "micOff" : "mic") : value === true ? "speakerOff" : "speaker"} />
    </button>
  {:else if control.kind === "toggle"}
    <label class="line" for={id} title={control.label}>
      <span class="name" class:on>
        {#if shown.icon}<Icon name={shown.icon} />{/if}
        {name}
      </span>
      <input {id} type="checkbox" role="switch" checked={on} disabled={locked || unread} onchange={(event) => headset.change(control, event.currentTarget.checked)} />
    </label>
  {:else if control.kind === "slider"}
    <div class="line" class:hidden={variant === "nested"}>
      <label class="name" for={id}>
        {#if shown.icon}<Icon name={shown.icon} />{/if}
        {name}
      </label>
      {#if variant !== "nested"}
        <output for={id}>{typeof value === "number" ? value : "–"}{unit && typeof value === "number" ? ` ${unit}` : ""}</output>
      {/if}
    </div>
    <div class="slide">
      <input
        {id}
        type="range"
        {min}
        {max}
        step={control.step}
        value={typeof value === "number" ? value : min}
        style:--fill="{filled}%"
        disabled={unread || headset.held > 0}
        oninput={(event) => headset.preview(control.id, Number(event.currentTarget.value))}
        onchange={(event) => headset.change(control, Number(event.currentTarget.value))}
      />
      {#if variant === "nested"}
        <output for={id}>{typeof value === "number" ? value : "–"}{unit && typeof value === "number" ? ` ${unit}` : ""}</output>
      {/if}
    </div>
  {:else if control.kind === "choice"}
    <span class="name" class:hidden={variant === "bare"}>{name}</span>
    {#if choices.length > FEW}
      <Picker label={name} value={typeof value === "string" ? value : ""} {choices} disabled={locked || unread} onpick={(choice) => headset.change(control, choice)} />
    {:else}
      <div class="chips" role="radiogroup" aria-label={name}>
        {#each choices as choice (choice)}
          <button type="button" role="radio" aria-checked={choice === value} disabled={locked || unread} onclick={() => choice !== value && headset.change(control, choice)}>{choice}</button>
        {/each}
      </div>
    {/if}
  {:else}
    <div class="bands" role="group" aria-label={control.label}>
      {#each bands as gain, index (index)}
        <label class="band">
          <output>{signed(gain)}</output>
          <input
            type="range"
            min={control.min ?? -12}
            max={control.max ?? 12}
            step="0.5"
            value={gain}
            aria-label="{BANDS[index]} hertz"
            disabled={(headset.resetting[control.id] ?? false) || headset.held > 0}
            oninput={(event) => headset.preview(control.id, withBand(index, event.currentTarget.value))}
            onchange={(event) => headset.change(control, withBand(index, event.currentTarget.value))}
          />
          <span>{BANDS[index]}</span>
        </label>
      {/each}
    </div>
    {#if control.resettable}
      <button type="button" class="quiet" onclick={() => headset.resetEq(control)} disabled={locked || unread}>Reset</button>
    {/if}
  {/if}

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
</div>

<style>
  .control {
    min-width: 0;
  }

  .line {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 1rem;
  }

  label.line {
    cursor: pointer;
  }

  .name {
    display: inline-flex;
    align-items: center;
    gap: 0.65rem;
  }

  .name :global(svg) {
    color: var(--dim);
    transition: color 0.25s ease;
  }

  .name.on :global(svg) {
    color: var(--accent);
  }

  .unread .name {
    color: var(--dim);
  }

  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  output {
    color: var(--dim);
    font-size: 0.85rem;
    font-variant-numeric: tabular-nums;
  }

  .slide {
    display: flex;
    align-items: center;
    gap: 0.8rem;
  }

  .slide input {
    flex: 1;
    min-width: 0;
  }

  .nested output {
    min-width: 3.4rem;
    text-align: right;
  }

  /* Switch */
  input[role="switch"] {
    appearance: none;
    position: relative;
    flex: none;
    width: 2.5rem;
    height: 1.45rem;
    margin: 0;
    background: var(--track);
    border-radius: 999px;
    cursor: pointer;
    transition: background 0.22s ease;
  }

  input[role="switch"]::after {
    content: "";
    position: absolute;
    top: 0.175rem;
    left: 0.175rem;
    width: 1.1rem;
    height: 1.1rem;
    background: #dfe3e8;
    border-radius: 50%;
    transition: transform 0.26s cubic-bezier(0.3, 1.4, 0.5, 1);
  }

  input[role="switch"]:checked {
    background: var(--accent);
  }

  input[role="switch"]:checked::after {
    background: #06130b;
    transform: translateX(1.05rem);
  }

  input[role="switch"]:disabled {
    cursor: default;
  }

  .unread input[role="switch"] {
    opacity: 0.35;
  }

  /* While a change settles, a ring breathes out from the thumb instead of the control greying. */
  [aria-busy="true"] input[role="switch"]::after {
    animation: settling var(--settle) ease-out;
  }

  /* The same ring for what has no thumb: the mute button, the chosen chip, the preset list, Reset. */
  [aria-busy="true"] .mute,
  [aria-busy="true"] .chips button[aria-checked="true"],
  [aria-busy="true"] .quiet,
  [aria-busy="true"] :global(.picker .current) {
    animation: settling var(--settle) ease-out;
  }

  @keyframes settling {
    from {
      box-shadow: 0 0 0 0 rgb(223 227 232 / 45%);
    }
    to {
      box-shadow: 0 0 0 0.55rem rgb(223 227 232 / 0%);
    }
  }

  .mute {
    display: grid;
    place-items: center;
    width: 2.6rem;
    height: 2.6rem;
    padding: 0;
    border-radius: 50%;
  }

  .mute[aria-pressed="true"] {
    color: var(--danger);
    border-color: color-mix(in srgb, var(--danger) 55%, transparent);
    background: color-mix(in srgb, var(--danger) 12%, transparent);
  }

  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }

  .chips button {
    flex: 1 0 auto;
    padding-inline: 0.65rem;
  }

  .chips button[aria-checked="true"] {
    color: #06130b;
    background: var(--accent);
    border-color: var(--accent);
  }

  .bands {
    display: grid;
    grid-template-columns: repeat(10, 1fr);
    gap: 0.15rem;
  }

  .band {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0.35rem;
    font-size: 0.7rem;
    color: var(--dim);
  }

  .band output {
    font-size: 0.7rem;
  }

  .band input {
    writing-mode: vertical-lr;
    direction: rtl;
    width: 1.4rem;
    height: 7.5rem;
  }

  .quiet {
    display: block;
    margin: 0.6rem 0 0 auto;
    padding: 0.3rem 0.8rem;
    font-size: 0.85rem;
  }

  .error {
    margin: 0.35rem 0 0;
    font-size: 0.8rem;
    color: var(--danger);
  }

  .mute + .error {
    position: absolute;
  }
</style>
