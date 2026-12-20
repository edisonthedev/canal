<script lang="ts" module>
  const PATHS = {
    refresh: "M20 11a8 8 0 1 0-2.3 6.3M20 4v7h-7",
    exit: "M10 4H6a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h4M16 8l4 4-4 4M20 12H9",
    close: "M6 6l12 12M18 6 6 18",
    plus: "M12 5v14M5 12h14",
    save: "M5 12.5 10 17l9-10",
    pencil: "M4 20h4L19 9l-4-4L4 16v4zM13.5 6.5l4 4",
    trash: "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5M14 11v5",
    speaker: "M4 9v6h4l5 4V5L8 9H4zM17 8.5a5 5 0 0 1 0 7",
    speakerOff: "M4 9v6h4l5 4V5L8 9H4zM17 9l5 6M22 9l-5 6",
    mic: "M12 3a3 3 0 0 0-3 3v5a3 3 0 0 0 6 0V6a3 3 0 0 0-3-3zM5 11a7 7 0 0 0 14 0M12 18v3",
    micOff: "M15 9.5V6a3 3 0 0 0-5.7-1.3M9 9v2a3 3 0 0 0 4.6 2.5M5 11a7 7 0 0 0 11 5.7M19 11a7 7 0 0 1-.4 2.3M12 18v3M4 4l16 16",
    bolt: "M13 3 5 13h6l-1 8 9-11h-6l1-7z",
    chevron: "m7 10 5 5 5-5",
    spatial: "M12 10.5a1.5 1.5 0 1 0 0 3 1.5 1.5 0 0 0 0-3zM7.8 7.8a6 6 0 0 0 0 8.4M16.2 7.8a6 6 0 0 1 0 8.4M4.9 4.9a10 10 0 0 0 0 14.2M19.1 4.9a10 10 0 0 1 0 14.2",
    bass: "M3 12c2.5 0 2.5-7 5-7s2.5 14 5 14 2.5-10 4.5-10 1.5 3 3.5 3",
    level: "M4 9h16M4 15h16M8 5v4M16 15v4",
    clarity: "M12 3v18M8 7v10M16 7v10M4 10v4M20 10v4",
    shield: "M12 3 5 6v5c0 4.6 2.9 8 7 10 4.1-2 7-5.400 7-10V6l-7-3z",
    gate: "M6 4v16M18 4v16M10 12h4",
    bars: "M5 20V10M12 20V4M19 20v-7",
    ear: "M7 9a5 5 0 0 1 10 0c0 3-3 3.500-3 7a3 3 0 0 1-5.500 1.700M10 9.500a2 2 0 0 1 4 0",
    power: "M12 3v9M6.6 6.6a8 8 0 1 0 10.8 0",
  };
  export type IconName = keyof typeof PATHS;
</script>

<script lang="ts">
  let { name, size = 18 }: { name: IconName; size?: number } = $props();
</script>

<svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={PATHS[name]} />
</svg>

<style>
  svg {
    flex: none;
  }
</style>
