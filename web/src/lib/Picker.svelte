<script lang="ts">
  import { tick } from "svelte";
  import Icon from "./Icon.svelte";
  import { filterChoices } from "./picker";

  let { label, value, choices, disabled = false, onpick }: { label: string; value: string; choices: string[]; disabled?: boolean; onpick: (choice: string) => void } = $props();

  const uid = $props.id();
  let open = $state(false);
  let query = $state("");
  let active = $state(0);
  let root: HTMLDivElement;
  let search = $state<HTMLInputElement>();
  let button: HTMLButtonElement;

  const found = $derived(filterChoices(choices, query));

  async function show() {
    open = true;
    query = "";
    active = Math.max(0, choices.indexOf(value));
    await tick();
    search?.focus();
    reveal();
  }

  function hide() {
    open = false;
    button.focus();
  }

  function pick(choice: string | undefined) {
    if (choice === undefined) return;
    hide();
    if (choice !== value) onpick(choice);
  }

  const reveal = () => document.getElementById(`${uid}-${active}`)?.scrollIntoView({ block: "nearest" });

  async function keys(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const step = event.key === "ArrowDown" ? 1 : -1;
      active = (active + step + found.length) % Math.max(found.length, 1);
      await tick();
      reveal();
    } else if (event.key === "Enter") {
      event.preventDefault();
      pick(found[active]);
    } else if (event.key === "Escape") {
      event.preventDefault();
      hide();
    }
  }

  function outside(event: PointerEvent) {
    if (open && !root.contains(event.target as Node)) open = false;
  }
</script>

<svelte:window onpointerdown={outside} />

<div class="picker" bind:this={root}>
  <button type="button" class="current" bind:this={button} {disabled} aria-haspopup="listbox" aria-expanded={open} aria-label="{label}: {value}" onclick={() => (open ? hide() : show())}>
    <span>{value || "Choose"}</span>
    <Icon name="chevron" />
  </button>

  {#if open}
    <div class="menu">
      <input
        bind:this={search}
        bind:value={query}
        oninput={() => (active = 0)}
        onkeydown={keys}
        type="search"
        placeholder="Search {choices.length}"
        role="combobox"
        aria-label="Search {label}"
        aria-expanded="true"
        aria-controls="{uid}-list"
        aria-activedescendant={found.length ? `${uid}-${active}` : undefined}
      />
      <ul id="{uid}-list" role="listbox" aria-label={label}>
        {#each found as choice, index (choice)}
          <!-- The keyboard is handled by the search box above. -->
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <li id="{uid}-{index}" role="option" aria-selected={choice === value} class:active={index === active} onclick={() => pick(choice)} onpointerenter={() => (active = index)}>
            {choice}
          </li>
        {:else}
          <li class="none" role="presentation">Nothing matches</li>
        {/each}
      </ul>
    </div>
  {/if}
</div>

<style>
  .picker {
    position: relative;
  }

  .current {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 0.75rem;
    width: 100%;
    text-align: left;
  }

  .current span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .menu {
    position: absolute;
    z-index: 5;
    inset: calc(100% + 0.4rem) 0 auto 0;
    padding: 0.4rem;
    background: var(--surface-2);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius);
    box-shadow: 0 18px 50px rgb(0 0 0 / 55%);
    animation: appear 0.16s ease-out;
  }

  input {
    width: 100%;
    padding: 0.55rem 0.7rem;
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--line);
    border-radius: 9px;
  }

  /* The list is already the thing in focus: a quiet edge is enough. */
  input:focus-visible {
    outline: none;
    border-color: color-mix(in srgb, var(--accent) 55%, transparent);
  }

  ul {
    max-height: 15rem;
    margin: 0.4rem 0 0;
    padding: 0;
    overflow-y: auto;
    list-style: none;
    scrollbar-width: thin;
  }

  li {
    padding: 0.45rem 0.7rem;
    border-radius: 8px;
    cursor: pointer;
  }

  li.active {
    background: rgb(255 255 255 / 6%);
  }

  li[aria-selected="true"] {
    color: var(--accent);
  }

  .none {
    color: var(--dim);
    cursor: default;
  }

  @keyframes appear {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
