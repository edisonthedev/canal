<script lang="ts">
  import { onMount } from "svelte";
  import { prefersReducedMotion } from "svelte/motion";
  import type { Effect } from "../scene/effects-map";
  import type { Part, View } from "../scene/motion";
  import type { Marker, Scene3D } from "../scene/stage";
  import Icon from "./Icon.svelte";
  import { PARTS } from "./parts";

  type Props = {
    view: View;
    shiftX?: number;
    shiftY?: number;
    effects?: readonly Effect[];
    soundMuted?: boolean;
    micMuted?: boolean;
    /** Raise to send a sound ring. */
    pulses?: number;
    /** Given once there is something to open: markers appear on the model. */
    onpick?: (part: Part) => void;
    onfail?: () => void;
  };
  let { view, shiftX = 0, shiftY = 0, effects = [], soundMuted = false, micMuted = false, pulses = 0, onpick, onfail }: Props = $props();

  let canvas: HTMLCanvasElement;
  let scene = $state.raw<Scene3D | null>(null);
  let markers = $state.raw<Marker[]>([]);

  onMount(() => {
    let gone = false;
    // The 3D library and the model are the biggest part of the app, so they load after the page is usable.
    import("../scene/stage")
      .then(async ({ createScene }) => {
        if (gone) return;
        const made = await createScene(canvas, view, prefersReducedMotion.current, (next) => (markers = next));
        // The page may have been left while the model was still arriving.
        if (gone) made.dispose();
        else scene = made;
      })
      .catch(() => onfail?.());
    return () => {
      gone = true;
      scene?.dispose();
    };
  });

  $effect(() => scene?.show(view, shiftX, shiftY));
  $effect(() => scene?.setEffects(effects));
  $effect(() => scene?.setMuted(soundMuted, micMuted));
  $effect(() => {
    if (pulses > 0) scene?.pulse();
  });
</script>

<svelte:window onpointermove={() => scene?.touch()} onkeydown={() => scene?.touch()} />

<div class="stage" class:ready={scene}>
  <canvas bind:this={canvas} aria-hidden="true"></canvas>

  {#if onpick}
    {#each markers as marker (marker.part)}
      {@const part = PARTS.find((p) => p.part === marker.part)!}
      {@const open = view === marker.part}
      <button
        type="button"
        class="marker"
        data-part={marker.part}
        class:open
        class:away={!marker.facing && !open}
        class:home={view === "home"}
        style:translate="{marker.x}px {marker.y}px"
        aria-label={open ? `Close ${part.label}` : `Open ${part.label}`}
        aria-pressed={open}
        tabindex={!marker.facing && !open ? -1 : 0}
        onclick={() => onpick(marker.part)}
      >
        <span class="dot"><Icon name={open ? "close" : part.icon} /></span>
        <span class="tag" aria-hidden="true">{part.label}</span>
      </button>
    {/each}
  {/if}
</div>

<style>
  .stage {
    position: absolute;
    inset: 0;
    overflow: hidden;
    opacity: 0;
    transition: opacity 0.6s ease;
  }

  .ready {
    opacity: 1;
  }

  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
  }

  /* A marker sits on its point of the model; `translate` follows it frame by frame. */
  .marker {
    position: absolute;
    top: -1.3rem;
    left: -1.3rem;
    display: flex;
    align-items: center;
    padding: 0;
    border: 0;
    border-radius: 999px;
    transition: opacity 0.3s ease;
  }

  .marker:hover:not(:disabled) {
    background: transparent;
  }

  .dot {
    position: relative;
    display: grid;
    place-items: center;
    width: 2.6rem;
    height: 2.6rem;
    color: var(--text);
    background: rgb(17 19 22 / 88%);
    border: 1px solid color-mix(in srgb, var(--accent) 60%, transparent);
    border-radius: 50%;
    transition:
      transform 0.25s cubic-bezier(0.3, 1.6, 0.5, 1),
      background 0.2s ease,
      color 0.2s ease;
  }

  .marker:hover .dot {
    transform: scale(1.12);
  }

  .open .dot {
    color: #06130b;
    background: var(--accent);
  }

  /* A few gentle rings say "press me", then it keeps still. */
  .home .dot::after {
    content: "";
    position: absolute;
    inset: -1px;
    border: 1px solid var(--accent);
    border-radius: 50%;
    opacity: 0;
    animation: ping 2.4s ease-out 0.8s 3;
  }

  @keyframes ping {
    from {
      opacity: 0.8;
      transform: scale(1);
    }
    to {
      opacity: 0;
      transform: scale(1.9);
    }
  }

  .tag {
    position: absolute;
    left: calc(100% + 0.5rem);
    padding: 0.15rem 0.6rem;
    font-size: 0.8rem;
    white-space: nowrap;
    background: rgb(17 19 22 / 70%);
    border: 1px solid var(--line);
    border-radius: 999px;
    opacity: 0;
    translate: -0.4rem 0;
    pointer-events: none;
    transition:
      opacity 0.2s ease,
      translate 0.25s ease;
  }

  .home .tag,
  .marker:hover .tag,
  .marker:focus-visible .tag {
    opacity: 1;
    translate: 0 0;
  }

  /* An open marker is a close button: its name would only mislead. */
  .marker.open .tag {
    opacity: 0;
  }

  .away {
    opacity: 0;
    pointer-events: none;
  }
</style>
