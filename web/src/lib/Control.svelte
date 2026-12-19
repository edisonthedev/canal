<script lang="ts">
  import type { Control } from "./canal";
  import type { Headset } from "./headset.svelte.js";

  const BANDS = ["32", "64", "125", "250", "500", "1k", "2k", "4k", "8k", "16k"];

  let { control, headset }: { control: Control; headset: Headset } = $props();

  const id = $derived(`control-${control.id}`);
  const value = $derived(headset.values[control.id]);
  const error = $derived(headset.errors[control.id]);
  const locked = $derived(headset.locked[control.id] ?? false);
  const unread = $derived(value === undefined);
  const bands = $derived(Array.isArray(value) ? value : []);
  const choices = $derived.by(() => {
    const listed = control.choices ?? [];
    return typeof value === "string" && !listed.includes(value) ? [...listed, value] : listed;
  });

  const withBand = (index: number, gain: string) => bands.map((old, i) => (i === index ? Number(gain) : old));
</script>

<div class="row" aria-busy={locked}>
  {#if control.kind === "eq"}
    <span class="label">{control.label}</span>
  {:else}
    <label for={id}>{control.label}</label>
  {/if}

  <div class="input">
    {#if control.kind === "toggle"}
      <input
        {id}
        type="checkbox"
        role="switch"
        checked={value === true}
        disabled={locked || unread}
        onchange={(event) => headset.change(control, event.currentTarget.checked)}
      />
    {:else if control.kind === "slider"}
      <input
        {id}
        type="range"
        min={control.min}
        max={control.max}
        step={control.step}
        value={typeof value === "number" ? value : control.min}
        disabled={unread}
        oninput={(event) => headset.preview(control.id, Number(event.currentTarget.value))}
        onchange={(event) => headset.change(control, Number(event.currentTarget.value))}
      />
      <output for={id}>{typeof value === "number" ? value : "?"}</output>
    {:else if control.kind === "choice"}
      <select {id} value={typeof value === "string" ? value : ""} disabled={locked || unread} onchange={(event) => headset.change(control, event.currentTarget.value)}>
        {#each choices as choice (choice)}
          <option value={choice}>{choice}</option>
        {/each}
      </select>
    {:else}
      <div class="bands">
        {#each bands as gain, index (index)}
          <label class="band">
            <output>{gain}</output>
            <input
              type="range"
              min={control.min ?? -12}
              max={control.max ?? 12}
              step="0.5"
              value={gain}
              disabled={headset.resetting[control.id] ?? false}
              oninput={(event) => headset.preview(control.id, withBand(index, event.currentTarget.value))}
              onchange={(event) => headset.change(control, withBand(index, event.currentTarget.value))}
            />
            <span>{BANDS[index]}</span>
          </label>
        {/each}
      </div>
      {#if control.resettable}
        <button type="button" onclick={() => headset.resetEq(control)} disabled={locked || unread}>Reset</button>
      {/if}
    {/if}
  </div>

  {#if error}
    <p class="error" role="alert">{error}</p>
  {/if}
</div>

<style>
  .row {
    display: grid;
    grid-template-columns: minmax(10rem, 1fr) 2fr;
    gap: 0.25rem 1rem;
    align-items: center;
    padding: 0.4rem 0;
  }

  .input {
    display: flex;
    gap: 0.75rem;
    align-items: center;
    min-width: 0;
  }

  .input > input[type="range"],
  select {
    flex: 1;
    min-width: 0;
  }

  .bands {
    display: flex;
    gap: 0.25rem;
  }

  .band {
    display: flex;
    flex-direction: column;
    align-items: center;
    font-size: 0.75rem;
  }

  .band input {
    writing-mode: vertical-lr;
    direction: rtl;
    height: 7rem;
  }

  .error {
    grid-column: 1 / -1;
    margin: 0;
    font-size: 0.85rem;
    color: light-dark(#b3261e, #ff8a80);
  }
</style>
