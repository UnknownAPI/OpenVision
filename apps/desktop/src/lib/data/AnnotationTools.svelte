<!--
  What floats over the foot of a sample: the tools of the hand, what the tool
  in the hand can be told, and how the picture is seen. The shapes come from
  the class (`AnnotateModel.typesOf`): nothing here knows a type.
-->
<script lang="ts">
  import { Popup } from '$lib/components/ui/popup';
  import { NumberField } from '$lib/components/ui/number';
  import { Slider } from '$lib/components/ui/field';
  import Brush from '@lucide/svelte/icons/brush';
  import ChevronUp from '@lucide/svelte/icons/chevron-up';
  import Eraser from '@lucide/svelte/icons/eraser';
  import Eye from '@lucide/svelte/icons/eye';
  import Maximize from '@lucide/svelte/icons/maximize';
  import Minus from '@lucide/svelte/icons/minus';
  import MousePointer from '@lucide/svelte/icons/mouse-pointer-2';
  import PaintBucket from '@lucide/svelte/icons/paint-bucket';
  import Plus from '@lucide/svelte/icons/plus';
  import Box from '@lucide/svelte/icons/scan-search';
  import Shapes from '@lucide/svelte/icons/shapes';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import type { AnnotateModel, AnnotateTool } from '$lib/state/annotate.svelte';
  import { number } from './show';

  let {
    annotate,
    percent,
    snap = $bindable(),
    sizing = $bindable(),
    onzoom,
    onactual,
    onfit,
  }: {
    annotate: AnnotateModel;
    percent: number;
    snap: boolean;
    /** The size of the brush is being changed away from the picture. */
    sizing: boolean;
    onzoom: (steps: 1 | -1) => void;
    onactual: () => void;
    onfit: () => void;
  } = $props();

  const types = $derived(annotate.typesOf(annotate.definition));
  const paints = $derived(annotate.paints(annotate.definition) || annotate.only !== null);
  const reads = $derived(new Set(annotate.assistant.ready ? Object.values(annotate.assistant.inputs).map((i) => i.from) : []));
  const drawing = $derived(typeof annotate.tool === 'object' ? annotate.tool.draw : null);
  /** The shape the one button of shapes stands for: the one used last, if the class has it. */
  let last = $state<string | null>(null);
  $effect(() => {
    if (drawing !== null) last = drawing;
  });
  const main = $derived(types.find((t) => t.id === last) ?? types[0] ?? null);
  let shapes = $state<HTMLElement>();
  let looks = $state<HTMLElement>();
  let open = $state<'shapes' | 'view' | null>(null);
  const brush = $derived(annotate.tool === 'brush' || annotate.tool === 'eraser');

  function use(tool: AnnotateTool): void {
    annotate.tool = tool;
    open = null;
  }
  // The slider goes by factors: one pixel matters at 2, not at 200.
  const place = (radius: number) => Math.log(radius);
  const radiusAt = (value: number) => Number(Math.exp(value).toPrecision(2));
</script>

{#snippet one(tool: AnnotateTool, Icon: typeof Brush, label: string, title: string, off = false)}
  <button
    class="tool"
    class:on={annotate.tool === tool}
    disabled={(tool !== 'select' && annotate.locked) || off}
    aria-label={label}
    aria-pressed={annotate.tool === tool}
    {title}
    onclick={() => use(tool)}
    data-testid="tool-{tool}"><Icon class="size-3.5" /></button
  >
{/snippet}

<!-- What the tool can be told stands beside the tools, above them where there is no room. -->
<div class="flex min-w-0 flex-row-reverse flex-wrap-reverse justify-end gap-1.5">
  {#if annotate.suggestion}
    <div class="group found" data-testid="assist-found" data-fresh={annotate.fresh}>
      <span class="px-1.5" class:text-muted-foreground={!annotate.fresh}>
        {annotate.suggestion.found.annotations.length === 0 ? 'No area found' : `${annotate.suggestion.found.annotations.length} proposed`}
        <span class="text-muted-foreground">{annotate.fresh ? `${number(annotate.suggestion.found.duration_ms, 3)} ms` : 'for the earlier points'}</span>
      </span>
      <button
        class="tool word strong"
        disabled={annotate.suggestion.found.annotations.length === 0 || !annotate.fresh}
        title={annotate.fresh ? 'Keeps it as a proposal to review (Enter)' : 'This answers the earlier points; the answer to the new ones is on its way'}
        onclick={() => annotate.accept()}
        data-testid="assist-accept">Keep</button
      >
      {#if annotate.refines}
        <button class="tool word" title="Runs again with the same points, starting from this area" onclick={() => annotate.assist(true)} data-testid="assist-refine">Refine</button>
      {/if}
      <button class="tool word" title="Escape" onclick={() => annotate.forgetPrompts()}>Discard</button>
      {#if annotate.assisting}<span class="px-1.5 text-muted-foreground" role="status" data-testid="assist-busy">Segmenting…</span>{/if}
    </div>
  {:else if annotate.assisting}
    <div class="group found"><span class="px-1.5 py-1 text-muted-foreground" role="status" data-testid="assist-busy">Segmenting…</span></div>
  {:else if brush}
    <div class="group">
      <span class="pl-1.5 text-muted-foreground">Size</span>
      <Slider
        class="mx-1 w-24"
        min={place(0.5)}
        max={place(500)}
        step={0.01}
        value={place(annotate.radius)}
        aria-label="Brush size"
        onpointerdown={() => (sizing = true)}
        onkeydown={() => (sizing = true)}
        onpointerup={() => (sizing = false)}
        onblur={() => (sizing = false)}
        oninput={(e) => (annotate.radius = radiusAt(e.currentTarget.valueAsNumber))}
      />
      <NumberField class="w-20" min={0.5} max={500} step={0.5} unit="px" bind:value={annotate.radius} label="Brush radius" title="Radius in pixels of the image ([ and ], or Ctrl and the wheel)" testid="brush-radius" />
      <label class="flex items-center gap-1 px-1.5" title="Painted pixels are removed from other areas"><input type="checkbox" bind:checked={annotate.exclusive} />Prevent overlap</label>
    </div>
  {/if}

  <div class="group relative" role="toolbar" aria-label="Annotation tools">
    {@render one('select', MousePointer, 'Select', 'Select and edit (V). Hold Space or the middle mouse button to pan with any tool')}
    {#if main}
      <button
        class="tool word"
        class:on={drawing !== null}
        disabled={annotate.locked}
        aria-pressed={drawing !== null}
        title="Draw: {main.name} (R)"
        onclick={() => use({ draw: main.id })}
        data-testid="tool-{main.id}"><Shapes class="size-3.5" />{main.name}</button
      >
      {#if types.length > 1}
        <button
          class="tool thin"
          bind:this={shapes}
          disabled={annotate.locked}
          aria-label="Other shapes"
          aria-haspopup="menu"
          aria-expanded={open === 'shapes'}
          title="Other shapes (press R again to cycle)"
          onclick={() => (open = open === 'shapes' ? null : 'shapes')}
          data-testid="tool-shapes"><ChevronUp class="size-3" /></button
        >
      {/if}
      {#if open === 'shapes'}
        <Popup anchor={shapes} side="above" align="end" role="menu" label="Other shapes" class="menu" onclose={() => (open = null)}>
          {#each types.filter((t) => t.id !== main.id) as t (t.id)}
            <button role="menuitem" onclick={() => use({ draw: t.id })} data-testid="tool-{t.id}">
              {t.name}<span class="text-muted-foreground">{t.gesture.kind === 'click' ? 'a click' : t.gesture.kind === 'drag' ? 'a drag' : 'clicks'}</span>
            </button>
          {/each}
        </Popup>
      {/if}
    {/if}
    {#if paints}
      <i></i>
      {@render one('brush', Brush, 'Brush', 'Paint (B)')}
      {@render one('eraser', Eraser, 'Eraser', 'Erase from Selected area (E)')}
      {@render one('fill', PaintBucket, 'Fill', annotate.only ? 'Fill holes and gaps of Selected area (G)' : 'Fill: select an area first', !annotate.only)}
    {/if}
    {#if reads.has('positive_points') || reads.has('box')}
      <i></i>
      {#if reads.has('positive_points')}{@render one('assist', Sparkles, 'Point and find', 'Point at an object, the workflow finds its outline (A)')}{/if}
      {#if reads.has('box')}{@render one('assist-box', Box, 'Box and find', 'Draw a box around an object, the workflow finds its outline')}{/if}
    {/if}
  </div>
</div>

<div class="group relative" role="toolbar" aria-label="Display">
  <button
    class="tool"
    bind:this={looks}
    aria-label="Display options"
    aria-expanded={open === 'view'}
    title="Labels, opacity, snapping"
    onclick={() => (open = open === 'view' ? null : 'view')}
    data-testid="annotate-look"><Eye class="size-3.5" /></button
  >
  {#if open === 'view'}
    <Popup anchor={looks} side="above" align="end" role="dialog" label="Display" class="menu" onclose={() => (open = null)}>
      <label><input type="checkbox" bind:checked={annotate.labels} />Class names</label>
      <label title="Snaps to pixel corners and to vertices of other annotations"><input type="checkbox" bind:checked={snap} />Snap to pixels and vertices</label>
      <label>Areas<Slider min={0} max={1} step={0.05} class="ml-auto w-24" bind:value={annotate.opacity} aria-label="Area opacity" /></label>
    </Popup>
  {/if}
  <i></i>
  <button class="tool" aria-label="Zoom out" title="Zoom out (−)" onclick={() => onzoom(-1)}><Minus class="size-3.5" /></button>
  <button class="tool percent" title="Actual size: one image pixel per screen pixel (Shift 1)" onclick={onactual}>{percent}%</button>
  <button class="tool" aria-label="Zoom in" title="Zoom in (+)" onclick={() => onzoom(1)}><Plus class="size-3.5" /></button>
  <button class="tool" aria-label="Fit" title="Fit image (0)" onclick={onfit}><Maximize class="size-3.5" /></button>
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
    font-size: var(--text-2xs);
    white-space: nowrap;
  }
  .found {
    outline: 1px dashed var(--primary);
    outline-offset: -1px;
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
    gap: 5px;
    min-width: 26px;
    height: 26px;
    border-radius: 7px;
    color: var(--muted-foreground);
    transition:
      background var(--motion-press) var(--ease),
      color var(--motion-press) var(--ease);
  }
  .word {
    padding: 0 7px;
  }
  .thin {
    min-width: 16px;
    margin-left: -3px;
  }
  .strong {
    color: var(--primary);
    font-weight: 600;
  }
  .tool:hover {
    background: var(--accent);
    color: var(--foreground);
  }
  .tool:focus-visible,
  :global(.menu) button:focus-visible {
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
    font-variant-numeric: tabular-nums;
  }
  :global(.menu) {
    display: flex;
    min-width: 13rem;
    flex-direction: column;
    padding: 4px;
  }
  :global(.menu) button,
  :global(.menu) label {
    display: flex;
    height: 28px;
    align-items: center;
    gap: 8px;
    border-radius: 6px;
    padding: 0 8px;
  }
  :global(.menu) button {
    justify-content: space-between;
  }
  :global(.menu) button:hover {
    background: var(--accent);
  }
</style>
