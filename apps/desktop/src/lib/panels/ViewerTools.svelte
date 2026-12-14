<!--
  What floats over the foot of a picture: the tools of the hand and what is
  seen of the picture on the left, the zoom on the right. Nothing here says what
  a tool does to a value: the viewer does (`ImageViewer.svelte`).
-->
<script lang="ts" module>
  export type ViewerTool = 'navigate' | 'draw' | 'measure' | 'profile';
</script>

<script lang="ts">
  import ChartColumn from '@lucide/svelte/icons/chart-column';
  import Hand from '@lucide/svelte/icons/hand';
  import Layers from '@lucide/svelte/icons/layers';
  import Maximize from '@lucide/svelte/icons/maximize';
  import Minus from '@lucide/svelte/icons/minus';
  import Plus from '@lucide/svelte/icons/plus';
  import Ruler from '@lucide/svelte/icons/ruler';
  import Spline from '@lucide/svelte/icons/spline';
  import SquareDashedMousePointer from '@lucide/svelte/icons/square-dashed-mouse-pointer';
  import type { Gesture } from '$lib/bindings/Gesture';

  let {
    tool,
    draw,
    ready,
    percent,
    layers = $bindable(),
    histogram = $bindable(),
    onpick,
    onzoom,
    onactual,
    onfit,
  }: {
    tool: ViewerTool;
    /** How a value of the edited input is drawn; `null`: there is none to draw. */
    draw: Gesture | null;
    /** There is a picture. */
    ready: boolean;
    percent: number;
    /** The panel of the layers is open; `null`: this picture has none. */
    layers: boolean | null;
    histogram: boolean;
    onpick: (tool: ViewerTool) => void;
    onzoom: (steps: 1 | -1) => void;
    onactual: () => void;
    onfit: () => void;
  } = $props();

  const how = $derived(
    draw?.kind === 'click' ? 'click where the new value goes' : draw?.kind === 'drag' ? 'drag over the picture' : 'click each point, then Enter or a double click',
  );
</script>

{#snippet one(of: ViewerTool, Icon: typeof Hand, label: string, title: string, testid?: string)}
  <button class="tool" class:on={tool === of} disabled={!ready} aria-label={label} aria-pressed={tool === of} {title} data-testid={testid} onclick={() => onpick(tool === of ? 'navigate' : of)}>
    <Icon class="size-3.5" />
  </button>
{/snippet}

<div class="group" role="toolbar" aria-label="Tools of the picture">
  {@render one('navigate', Hand, 'Move the picture', 'Move the picture, take a shape by its handles or its outline (V). With another tool: the space bar or the middle button')}
  {#if draw}
    {@render one('draw', SquareDashedMousePointer, 'Draw a new value', `Draw: ${how} (D, Esc cancels)`, 'draw-tool')}
  {/if}
  {@render one('measure', Ruler, 'Measure tool', 'Measure: distance and angle, circle, rectangle, polygon (M). Temporary, not saved in the workflow', 'measure-tool')}
  {@render one('profile', Spline, 'Profile tool', 'Profile: drag over the picture to plot the values along a line (P, Esc clears it)')}
  <i></i>
  {#if layers !== null}
    <button class="tool" class:on={layers} aria-label="Overlay layers" aria-pressed={layers} title="Overlay layers: what is drawn over the picture, in which order and how" onclick={() => (layers = !layers)}>
      <Layers class="size-3.5" />
    </button>
  {/if}
  <button class="tool" class:on={histogram} disabled={!ready} aria-label="Histogram" aria-pressed={histogram} title="Histogram of the part that is seen, from its source pixels" onclick={() => (histogram = !histogram)}>
    <ChartColumn class="size-3.5" />
  </button>
</div>
<div class="group" role="toolbar" aria-label="Zoom">
  <button class="tool" disabled={!ready} aria-label="Zoom out" title="Zoom out (−)" onclick={() => onzoom(-1)}><Minus class="size-3.5" /></button>
  <button
    class="tool percent"
    disabled={!ready}
    title="Show at 100 %"
    aria-label="Show at 100 %, now {percent} %"
    onclick={onactual}><span data-testid="image-zoom" title="Image pixels per device pixel. A click shows every image pixel on one of the screen (1)">{percent}%</span></button
  >
  <button class="tool" disabled={!ready} aria-label="Zoom in" title="Zoom in (+)" onclick={() => onzoom(1)}><Plus class="size-3.5" /></button>
  <button class="tool" disabled={!ready} aria-label="Fit" title="The whole picture (0, or a double click)" onclick={onfit}><Maximize class="size-3.5" /></button>
</div>

<style>
  .group {
    display: flex;
    align-items: center;
    gap: 1px;
    padding: 3px;
    border-radius: 10px;
    background: var(--popover);
    box-shadow: var(--shadow-sheet);
    pointer-events: auto;
  }
  .group i {
    width: 1px;
    height: 14px;
    margin: 0 3px;
    background: var(--border);
  }
  .tool {
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 26px;
    height: 26px;
    border-radius: 7px;
    color: var(--muted-foreground);
    transition:
      background var(--motion-press) var(--ease),
      color var(--motion-press) var(--ease);
  }
  .tool:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .tool:focus-visible {
    outline: 2px solid var(--ring);
    outline-offset: -1px;
  }
  .tool.on {
    background: color-mix(in oklch, var(--primary) 14%, transparent);
    color: var(--primary);
  }
  .tool:disabled {
    opacity: 0.4;
    pointer-events: none;
  }
  .percent {
    min-width: 42px;
    font-size: 11px;
    font-variant-numeric: tabular-nums;
  }
</style>
