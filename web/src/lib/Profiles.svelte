<script lang="ts" module>
  /** A spring as a sampled easing: quick off the mark and settling without a bounce. */
  const SPRING = (() => {
    const stiffness = 15;
    const damping = 0.92;
    const ring = stiffness * Math.sqrt(1 - damping * damping);
    const at = (t: number) => 1 - Math.exp(-damping * stiffness * t) * (Math.cos(ring * t) + ((damping * stiffness) / ring) * Math.sin(ring * t));
    // Sampled over the 0.55s the transition lasts, by which time it has come to rest.
    const points = Array.from({ length: 33 }, (_, i) => (i === 32 ? 1 : +at((i / 32) * 0.55).toFixed(4)));
    return `linear(${points.join(",")})`;
  })();

  /** The two halves of the thumb's outline, both starting at the bottom centre. Drawn for a
   *  112 by 33 pixel thumb, just inside its edge. */
  const HALVES = ["M56 31H95.5A14.5 14.5 0 0 0 95.5 2H56", "M56 31H16.5A14.5 14.5 0 0 1 16.5 2H56"];

  /** Each half is drawn as faint layers, each stopping a little short of the one before. Laid
   *  over each other they fade in towards the tip, which therefore has no hard end. */
  const FEATHER = [0, 0.035, 0.07, 0.105, 0.14, 0.175];
  /** Far enough for the shortest layer to close the outline too. */
  const WHOLE = 1.2;
  /** Just closed: emptying starts here, so that it shows at once. */
  const FULL = 1.175;
  /** How the progress runs when nobody knows how long is left: it sets off from rest, then
   *  goes ever slower, so that it never reaches the end and never quite stops. */
  const CREEP = (() => {
    const ms = 12_000;
    const eased = (t: number) => 1 - (1 + t / 900) * Math.exp(-t / 900);
    const points = Array.from({ length: 241 }, (_, i) => +(eased((i / 240) * ms) / eased(ms)).toFixed(4));
    return { ms, easing: `linear(${points.join(",")})` };
  })();
  /** The thumb arrives first, and the outline starts from there. */
  const LANDED = 300;
</script>

<script lang="ts">
  import { tick, untrack } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { prefersReducedMotion } from "svelte/motion";
  import { fade, fly, scale, slide } from "svelte/transition";
  import { HOLDING, type Headset } from "./headset.svelte.js";
  import Icon from "./Icon.svelte";
  import { MAX_PROFILES, NAME_LENGTH, activeProfile, cleanName, loadProfiles, nextName, saveProfiles, snapshot, type Profile } from "./profiles";

  let { headset, onnotice }: { headset: Headset; onnotice: (message: string) => void } = $props();

  let saved = $state.raw(loadProfiles());
  /** The profile whose menu is open and where to open it, and the one whose name is being typed. */
  let menu = $state.raw<{ id: string; x: number } | null>(null);
  let renaming = $state<string | null>(null);
  let deleting = $state(false);
  /** The profile on its way to the headset. */
  let sending = $state<string | null>(null);
  /** The progress around it: running, full and fading out, or emptying while Canal cools down. */
  let line = $state<"running" | "done" | "cooling" | null>(null);
  let thumb: HTMLElement | undefined;

  let outline: SVGElement | undefined;
  let run: Animation | undefined;
  /** Whether there are profiles out of sight to either side. */
  let beyond = $state.raw({ left: false, right: false });
  let root = $state<HTMLElement>();
  let track = $state<HTMLElement>();

  const move = $derived(prefersReducedMotion.current ? 0 : 1);
  const active = $derived(activeProfile(saved, headset.controls, headset.values));
  // While one is on its way it is the one selected, not the one still matching.
  const selected = $derived(sending ?? active.id);
  const at = $derived(saved.profiles.findIndex((profile) => profile.id === selected));
  // The thumb fades out where it was, rather than sliding off.
  let last = 0;
  const place = $derived(at < 0 ? last : (last = at));
  const drifted = $derived(!sending && active.changed ? saved.profiles.find((profile) => profile.id === active.id) : undefined);
  const chosen = $derived(saved.profiles.find((profile) => profile.id === menu?.id));
  const busy = $derived(headset.applying || headset.reading);
  // Canal is spacing changes out, or holding everything: no profile is sent meanwhile.
  const cooling = $derived(headset.cooling);
  /** Nothing to save yet: no headset read, or one is being read or written. */
  const unready = $derived(busy || headset.battery === null);
  const rise = $derived({ y: 8 * move, duration: 260 * move, easing: cubicOut });

  const item = (id: string | null) => track?.querySelector<HTMLElement>(`[data-id="${CSS.escape(id ?? "")}"]`);

  function edges() {
    if (!track) return;
    const left = track.scrollLeft > 1;
    const right = track.scrollLeft + track.clientWidth < track.scrollWidth - 1;
    if (left !== beyond.left || right !== beyond.right) beyond = { left, right };
  }

  /** Keeps the selected one in sight where they do not all fit. */
  function reveal() {
    const chip = item(selected);
    if (track && chip && (chip.offsetLeft < track.scrollLeft || chip.offsetLeft + chip.offsetWidth > track.scrollLeft + track.clientWidth)) {
      track.scrollTo({ left: chip.offsetLeft - (track.clientWidth - chip.offsetWidth) / 2, behavior: move ? "smooth" : "auto" });
    }
    edges();
  }

  $effect(() => {
    void selected;
    void saved;
    void tick().then(reveal);
  });

  const watched = (node: HTMLElement) => {
    const observer = new ResizeObserver(edges);
    observer.observe(node);
    return () => observer.disconnect();
  };

  /** A mouse wheel only goes up and down. */
  function wheel(event: WheelEvent) {
    if (!track || !(beyond.left || beyond.right) || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
    event.preventDefault();
    track.scrollLeft += event.deltaY;
  }

  function keep(profiles: Profile[], used: string | null) {
    saved = { profiles, last: used };
    if (!saveProfiles(saved)) onnotice("Your browser would not save the profiles.");
  }

  function current() {
    const values = snapshot(headset.controls, headset.values);
    if (Object.keys(values).length) return values;
    onnotice("There are no readable settings to save.");
    return null;
  }

  function add() {
    const values = current();
    if (!values) return;
    const id = crypto.randomUUID();
    menu = null;
    renaming = id;
    keep([...saved.profiles, { id, name: nextName(saved.profiles), values }], id);
  }

  const patched = (id: string, patch: Partial<Profile>) => saved.profiles.map((other) => (other.id === id ? { ...other, ...patch } : other));

  function update(profile: Profile) {
    const values = current();
    if (!values) return;
    keep(patched(profile.id, { values }), profile.id);
    close();
  }

  function remove(profile: Profile) {
    if (!deleting) {
      deleting = true;
      return;
    }
    keep(
      saved.profiles.filter((other) => other.id !== profile.id),
      saved.last === profile.id ? null : saved.last,
    );
    menu = null;
  }

  function edit(profile: Profile) {
    menu = null;
    renaming = profile.id;
  }

  function rename(profile: Profile, typed: string) {
    // Escape has already put the old name back by the time the field loses focus.
    if (renaming !== profile.id) return;
    renaming = null;
    const name = cleanName(typed);
    if (!name || name === profile.name) return;
    keep(patched(profile.id, { name }), saved.last);
  }

  async function apply(profile: Profile) {
    if (busy || cooling) return;
    menu = null;
    const values = snapshot(headset.controls, profile.values);
    sending = profile.id;
    keep(saved.profiles, profile.id);
    run?.cancel();
    line = "running";
    const creeping = (run = outline?.animate({ "--reach": ["0", "0.94"] }, { duration: move * CREEP.ms, delay: LANDED, easing: CREEP.easing, fill: "both" }));
    const message = await headset.apply(values);
    sending = null;
    if (!message) return void finish(creeping);
    onnotice(message);
    if (headset.readyAt > Date.now()) drain();
    else {
      line = null;
      // Stopped once it has faded, rather than left to run unseen.
      setTimeout(() => run === creeping && creeping?.cancel(), 300);
    }
  }

  /** Takes the progress from wherever it got to up to the end, then lets it fade, or empties it
   *  where a wait follows. It does so for every switch, however quick: one that plays only sometimes looks broken. */
  async function finish(creeping: Animation | undefined) {
    if (!outline || !creeping) {
      line = null;
      return;
    }
    // The headset can be done before the thumb has arrived. Wait for it then.
    const wait = move * Math.max(0, LANDED - Number(creeping.currentTime));
    const from = getComputedStyle(outline).getPropertyValue("--reach");
    creeping.cancel();
    // The further it has to go, the longer it takes, so that it never races to the end. Where a
    // wait follows it closes quickly, so that the emptying has time to be seen.
    const ms = move * (cooling ? 450 : 500 + 900 * (WHOLE - Number(from)));
    const rest = (run = outline.animate({ "--reach": [from, String(WHOLE)] }, { duration: ms, delay: wait, easing: "cubic-bezier(0.4, 0.4, 0.5, 1)", fill: "both" }));
    // Another profile may have been picked meanwhile, which cancels this and starts over.
    await rest.finished.then(
      () => run === rest && (headset.readyAt > Date.now() ? drain() : (line = "done")),
      () => {},
    );
  }

  /** The outline empties while Canal cools down. Once it has gone, another can be picked. */
  function drain() {
    const ms = headset.readyAt - Date.now();
    if (!outline || ms <= 0) return;
    run?.cancel();
    line = "cooling";
    // Without motion it simply stays until the wait is over.
    const emptied = (run = outline.animate({ "--reach": [String(FULL), move ? "0" : String(FULL)] }, { duration: ms, fill: "both" }));
    emptied.finished.then(
      () => run === emptied && (line = null),
      () => {},
    );
  }

  $effect(() => {
    if (!cooling) return;
    untrack(() => {
      // Slowed by something else, such as a switch in a panel: show that too.
      if (!sending && line !== "running") void tick().then(drain);
    });
  });

  /** A small tug towards the one asked for, and back: heard, but not yet. */
  function refuse(profile: Profile) {
    const towards = Math.sign(saved.profiles.indexOf(profile) - place);
    const nudge = (x: number) => ({ translate: `${x * towards}px 0` });
    if (move) thumb?.animate([nudge(0), nudge(7), nudge(-2), nudge(0)], { duration: 420, easing: "ease-in-out" });
  }

  const keepOutline = (node: SVGElement) => {
    outline = node;
  };
  const keepThumb = (node: HTMLElement) => {
    thumb = node;
  };

  /** A click picks a profile. A click on the one already picked, or a right click, opens its menu. */
  function pick(profile: Profile) {
    if (headset.applying) return;
    if (selected === profile.id) toggle(profile.id);
    else if (cooling) refuse(profile);
    else void apply(profile);
  }

  function toggle(id: string) {
    const chip = item(id);
    if (menu?.id === id || headset.applying || !chip || !root) {
      menu = null;
      return;
    }
    const box = chip.getBoundingClientRect();
    // Over its profile, but never past either edge of the window. The menu is 14rem wide.
    const half = 7 * parseFloat(getComputedStyle(document.documentElement).fontSize) + 8;
    const middle = Math.min(Math.max(box.left + box.width / 2, half), window.innerWidth - half);
    deleting = false;
    menu = { id, x: Math.round(middle - root.getBoundingClientRect().left) };
  }

  /** Closing the menu hands the keyboard back to the profile that opened it. */
  function close() {
    const id = menu?.id ?? null;
    menu = null;
    item(id)?.querySelector("button")?.focus({ preventScroll: true });
  }

  function typing(event: KeyboardEvent, profile: Profile) {
    if (event.key === "Enter") rename(profile, (event.currentTarget as HTMLInputElement).value);
    else if (event.key === "Escape") {
      event.preventDefault();
      renaming = null;
    }
  }

  const select = (field: HTMLInputElement) => {
    field.focus({ preventScroll: true });
    field.select();
  };

  const focus = (node: HTMLElement) => node.focus({ preventScroll: true });
</script>

<svelte:window
  onkeydown={(event) => event.key === "Escape" && menu && close()}
  onpointerdown={(event) => menu && !root?.contains(event.target as Node) && (menu = null)}
  onresize={() => ((menu = null), reveal())}
/>

<div bind:this={root} class="profiles" class:cooling={cooling > 0} role="group" aria-label="Profiles" style:--spring={SPRING} in:fly={{ y: 14 * move, duration: 420 * move, easing: cubicOut }}>
  {#if headset.held && !chosen && saved.profiles.length}
    <div class="above">
      <div class="note glass" role="status" transition:fly={rise}>{HOLDING}</div>
    </div>
  {:else if drifted && !chosen}
    <div class="above">
      <div class="drift glass" transition:fly={rise}>
        <span>Edited</span>
        <button type="button" onclick={() => apply(drifted)} disabled={busy || cooling > 0}>Revert</button>
        <button type="button" class="keep" onclick={() => update(drifted)} disabled={busy}>Save</button>
      </div>
    </div>
  {/if}

  {#if chosen && menu}
    <div class="menu glass" style:left="{menu.x}px" transition:scale={{ start: 0.92, duration: 220 * move, easing: cubicOut }}>
      <button type="button" {@attach focus} onclick={() => update(chosen)} disabled={busy}>Save current settings<Icon name="save" size={15} /></button>
      <button type="button" onclick={() => edit(chosen)}>Rename<Icon name="pencil" size={15} /></button>
      <hr />
      <button type="button" class="delete" onclick={() => remove(chosen)}>{deleting ? "Confirm delete" : "Delete"}<Icon name="trash" size={15} /></button>
    </div>
  {/if}

  {#if saved.profiles.length}
    <div class="segmented glass">
      <div bind:this={track} class="track" class:left={beyond.left} class:right={beyond.right} onscroll={() => ((menu = null), edges())} onwheel={wheel} {@attach watched}>
        <span class="thumb" class:gone={at < 0} style:--at={place} {@attach keepThumb}>
          <span class="flash" class:done={line === "done" || line === "cooling"}></span>
          <svg class="progress {line ?? ''}" viewBox="0 0 112 33" aria-hidden="true" {@attach keepOutline}>
            {#each HALVES as half}
              {#each FEATHER as back}
                <path d={half} pathLength="1" style:--back={back} />
              {/each}
            {/each}
          </svg>
        </span>

        {#each saved.profiles as profile (profile.id)}
          {@const on = selected === profile.id}
          <!-- Once a new one has grown to its place, the dock can scroll to it. -->
          <div class="item" class:on class:open={menu?.id === profile.id} data-id={profile.id} transition:slide={{ axis: "x", duration: 320 * move, easing: cubicOut }} onintroend={reveal} onoutroend={edges}>
            {#if renaming === profile.id}
              <input
                type="text"
                aria-label="Profile name"
                spellcheck="false"
                autocomplete="off"
                maxlength={NAME_LENGTH}
                value={profile.name}
                {@attach select}
                onkeydown={(event) => typing(event, profile)}
                onblur={(event) => rename(profile, event.currentTarget.value)}
              />
            {:else}
              <button
                type="button"
                class="name"
                aria-pressed={on}
                aria-disabled={headset.applying || (cooling > 0 && !on)}
                aria-haspopup={on}
                aria-expanded={menu?.id === profile.id}
                title={on ? "Click again for options" : undefined}
                onclick={() => pick(profile)}
                ondblclick={() => edit(profile)}
                oncontextmenu={(event) => (event.preventDefault(), toggle(profile.id))}
              >
                <span>{profile.name}</span>
              </button>
            {/if}
          </div>
        {/each}
      </div>
    </div>

    {#if saved.profiles.length < MAX_PROFILES}
      <button type="button" class="add glass" aria-label="Save the current settings as a profile" title="Save the current settings as a profile" disabled={unready} onclick={add} in:fade={{ duration: 200 * move }}>
        <Icon name="plus" size={15} />
      </button>
    {/if}
  {:else}
    <button type="button" class="first glass" disabled={unready} onclick={add}><Icon name="plus" size={15} />Save as profile</button>
  {/if}

  {#if headset.applying}<span class="said" role="status">Applying profile</span>{/if}
</div>

<style>
  /* The dock sits dead centre: the room for the add button is matched on the other side. */
  .profiles {
    /* In whole pixels: edges that fall between two pixels are drawn jagged. */
    --segment: 112px;
    --height: 33px;
    --edge: 3px;
    --side: calc(var(--height) + 2 * var(--edge));
    position: relative;
    display: grid;
    grid-template-columns: var(--side) minmax(0, max-content) var(--side);
    justify-content: center;
    align-items: center;
    column-gap: 8px;
    max-width: calc(100vw - 24px);
    font-size: 0.85rem;
  }

  .glass {
    background: rgb(27 30 35 / 94%);
    border: 0;
    box-shadow:
      inset 0 0 0 1px rgb(255 255 255 / 6%),
      0 8px 28px rgb(0 0 0 / 32%);
  }

  .segmented {
    grid-row: 1;
    grid-column: 2;
    min-width: 0;
    border-radius: 999px;
  }

  .track {
    position: relative;
    display: flex;
    padding: var(--edge);
    overflow-x: auto;
    scrollbar-width: none;
    border-radius: 999px;
    --fade-left: 0rem;
    --fade-right: 0rem;
  }

  /* Only where there is something to fade: a mask softens everything under it. */
  .track.left,
  .track.right {
    mask-image: linear-gradient(90deg, transparent, #000 var(--fade-left), #000 calc(100% - var(--fade-right)), transparent);
  }

  /* Profiles slide out of sight on the side that has more, instead of being cut off. */
  .track.left {
    --fade-left: 1.6rem;
  }

  .track.right {
    --fade-right: 1.6rem;
  }

  /* One size, moved only by a transform, so it glides without redrawing anything. */
  .thumb {
    position: absolute;
    top: var(--edge);
    left: var(--edge);
    width: var(--segment);
    height: var(--height);
    background: rgb(255 255 255 / 11%);
    border-radius: 999px;
    box-shadow:
      inset 0 1px 0 rgb(255 255 255 / 7%),
      0 1px 3px rgb(0 0 0 / 35%);
    transform: translateX(calc(var(--at) * 100%));
    will-change: transform;
    transition:
      transform 0.55s var(--spring),
      opacity 0.25s ease;
  }

  .thumb.gone {
    opacity: 0;
  }

  .item {
    position: relative;
    flex: none;
    width: var(--segment);
    height: var(--height);
    overflow: hidden;
    border-radius: 999px;
  }

  .item button,
  input {
    display: block;
    width: 100%;
    height: 100%;
    padding: 0 0.6rem;
    font: inherit;
    line-height: var(--height);
    text-align: center;
    border: 0;
    border-radius: 999px;
  }

  .name {
    color: var(--dim);
    outline-offset: -2px;
    transition: color 0.3s ease;
  }

  .item .name:hover {
    color: var(--text);
    background: transparent;
  }

  .name span {
    display: block;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
    transition:
      scale 0.2s ease,
      opacity 0.35s ease;
  }

  .name:active span {
    scale: 0.95;
  }

  .on .name {
    color: var(--text);
  }

  /* A right click on one that is not selected shows which one the menu belongs to. */
  .item.open:not(.on) {
    background: rgb(255 255 255 / 5%);
  }

  /* How far round the outline has got, from 0 to 1. Registered so that it can be animated. */
  @property --reach {
    syntax: "<number>";
    inherits: true;
    initial-value: 0;
  }

  /* A fine outline rises from the bottom centre up both sides and closes at the top. It is
     meant to be noticed only by someone already looking. */
  .progress {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    overflow: visible;
    fill: none;
    opacity: 0;
    transition: opacity 0.3s ease;
  }

  .progress.running {
    opacity: 1;
    transition: opacity 0.6s ease 0.3s;
  }

  .progress.cooling {
    opacity: 1;
  }

  /* Held whole for a moment, then let go slowly. */
  .progress.done {
    transition: opacity 0.9s ease 0.35s;
  }

  .progress path {
    stroke: var(--accent);
    stroke-width: 1.5;
    stroke-opacity: 0.12;
    stroke-dasharray: max(0px, calc((var(--reach) - var(--back)) * 1px)) 2px;
  }

  /* Arriving: a breath of light inside the thumb. Drawn once and only faded, so that it costs
     no redrawing while it shows. */
  .flash {
    position: absolute;
    inset: 0;
    border-radius: inherit;
    box-shadow: inset 0 0 10px color-mix(in srgb, var(--accent) 28%, transparent);
    opacity: 0;
    will-change: opacity;
  }

  .flash.done {
    animation: flash 1.4s ease-in-out;
  }

  /* Taking unusually long: the outline breathes, to show it has not stuck. */
  .progress.running path {
    animation: breathe 1.4s ease-in-out 5s infinite alternate;
  }

  @keyframes flash {
    45% {
      opacity: 1;
    }
  }

  @keyframes breathe {
    to {
      stroke-opacity: 0.07;
    }
  }

  /* Cooling down: the others step back until they can be picked again. */
  .cooling .item:not(.on) .name {
    cursor: default;
  }

  .cooling .item:not(.on) .name span {
    scale: 1;
    opacity: 0.4;
  }

  .note {
    padding: 0.35rem 0.95rem;
    color: var(--dim);
    white-space: nowrap;
    border-radius: 999px;
  }

  input {
    color: var(--text);
    background: transparent;
    outline: 0;
    caret-color: var(--accent);
  }

  input::selection {
    background: color-mix(in srgb, var(--accent) 35%, transparent);
  }

  .item:not(.on):has(input) {
    background: rgb(255 255 255 / 7%);
  }

  .add,
  .first {
    display: flex;
    grid-row: 1;
    align-items: center;
    justify-content: center;
    gap: 0.5rem;
    height: var(--side);
    color: var(--dim);
    border-radius: 999px;
  }

  .add {
    grid-column: 3;
    width: var(--side);
    padding: 0;
  }

  .first {
    grid-column: 2;
    padding: 0 1.2rem 0 1rem;
    white-space: nowrap;
  }

  .add:hover:not(:disabled),
  .first:hover:not(:disabled) {
    color: var(--text);
    background: rgb(46 50 58 / 80%);
  }

  .add:active:not(:disabled),
  .first:active:not(:disabled) {
    scale: 0.95;
  }

  .above {
    position: absolute;
    bottom: calc(100% + 0.6rem);
    left: 0;
    right: 0;
    display: flex;
    justify-content: center;
  }

  .drift {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: var(--edge) var(--edge) var(--edge) 0.9rem;
    white-space: nowrap;
    border-radius: 999px;
  }

  .drift span {
    margin-right: 0.6rem;
    color: var(--dim);
  }

  .drift button {
    padding: 0.2rem 0.85rem;
    border: 0;
    border-radius: 999px;
  }

  .drift .keep {
    background: rgb(255 255 255 / 11%);
  }

  .drift .keep:hover:not(:disabled) {
    background: rgb(255 255 255 / 17%);
  }

  /* The menu lies over the headset, which shows through it, frosted. */
  .menu.glass {
    background: rgb(30 33 39 / 78%);
    backdrop-filter: blur(24px) saturate(1.4);
  }

  .menu {
    position: absolute;
    bottom: calc(100% + 0.6rem);
    translate: -50% 0;
    display: grid;
    width: 14rem;
    padding: 0.3rem;
    border-radius: var(--radius);
    transform-origin: bottom center;
    z-index: 1;
  }

  .menu button {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 0.45rem 0.7rem;
    border: 0;
    border-radius: 9px;
    outline-offset: -2px;
  }

  .menu button:hover:not(:disabled) {
    background: rgb(255 255 255 / 9%);
  }

  .menu hr {
    width: 100%;
    margin: 0.3rem 0;
    border: 0;
    border-top: 1px solid rgb(255 255 255 / 8%);
  }

  .menu .delete {
    color: var(--danger);
  }

  .said {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }

  /* No room to spare for the empty side, and none may be left where the add button is not. */
  @media (max-width: 34rem) {
    .profiles {
      display: flex;
    }

    .add {
      flex: none;
    }
  }
</style>
