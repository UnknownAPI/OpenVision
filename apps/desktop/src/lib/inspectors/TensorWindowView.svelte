<script lang="ts">
  // A bounded look into a tensor output of the last run (ADR 0056).
  //
  // Generic: driven by the tensor's summary (shape, axis names). The leading
  // axes are fixed by index (a batch, a channel), the backend computes the
  // statistics and a histogram of what remains and returns at most `limit`
  // elements; nothing else is transferred. Values are shown as numbers in
  // rows of the last axis. When two axes remain, "Map" asks for the
  // selection as block means (ADR 0059) and draws them in grey levels from
  // the finite minimum to the maximum; it is a picture of numbers, labelled
  // as such, not an image of the scene.
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import { Button } from '$lib/components/ui/button';
  import { NumberField } from '$lib/components/ui/number';
  import type { FeatureMap } from '$lib/bindings/FeatureMap';
  import type { TensorSummary } from '$lib/bindings/TensorSummary';
  import type { TensorWindow } from '$lib/bindings/TensorWindow';

  const LIMIT = 64;

  let {
    summary,
    fetch,
    fetchMap = null,
    run,
  }: {
    summary: TensorSummary;
    /** Asks the backend for a window. */
    fetch: (index: number[], offset: number, limit: number) => Promise<TensorWindow>;
    /** Asks the backend for a feature map of a two-axis selection. */
    fetchMap?: ((index: number[], maxSide: number) => Promise<FeatureMap>) | null;
    /** Changes when a new run replaces the values. */
    run: unknown;
  } = $props();

  const rank = $derived(summary.shape.length);
  /** Axes fixed by index: all but the last two. */
  const fixed = $derived(Math.max(rank - 2, 0));
  let index = $state<number[]>([]);
  let offset = $state(0);
  let window = $state<TensorWindow | null>(null);
  let error = $state<string | null>(null);

  // A new tensor (another shape) starts at the first slice.
  $effect.pre(() => {
    const n = fixed;
    void summary.shape.join(',');
    index = Array.from({ length: n }, () => 0);
    offset = 0;
  });

  $effect(() => {
    const at = [...index];
    const from = offset;
    void run;
    let current = true;
    error = null;
    fetch(at, from, LIMIT).then(
      (w) => {
        if (current) window = w;
      },
      (e: unknown) => {
        if (current) {
          window = null;
          error = e instanceof Error ? e.message : String(e);
        }
      },
    );
    return () => {
      current = false;
    };
  });

  const MAP_SIDE = 128;
  let showMap = $state(false);
  let map = $state.raw<FeatureMap | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);

  // The map follows the selection and the run while it is shown.
  $effect(() => {
    const at = [...index];
    void run;
    if (!showMap || !fetchMap || (window && window.shape.length !== 2)) {
      map = null;
      return;
    }
    let current = true;
    fetchMap(at, MAP_SIDE).then(
      (m) => {
        if (current) map = m;
      },
      (e: unknown) => {
        if (current) error = e instanceof Error ? e.message : String(e);
      },
    );
    return () => {
      current = false;
    };
  });

  $effect(() => {
    if (!canvas || !map) return;
    const { rows, cols, values, low, high } = map;
    canvas.width = cols;
    canvas.height = rows;
    const context = canvas.getContext('2d');
    if (!context) return;
    const pixels = context.createImageData(cols, rows);
    const span = low !== null && high !== null && high > low ? high - low : 1;
    for (let i = 0; i < rows * cols; i++) {
      const v = values[i];
      const o = i * 4;
      if (v === null || v === undefined || low === null) {
        // No finite element: magenta, never a grey level.
        pixels.data.set([255, 0, 255, 255], o);
      } else {
        const g = Math.round(((v - low) / span) * 255);
        pixels.data.set([g, g, g, 255], o);
      }
    }
    context.putImageData(pixels, 0, 0);
  });

  /** The histogram's bars as heights from 0 to 1. */
  const bars = $derived.by(() => {
    const counts = window?.histogram.counts ?? [];
    const top = Math.max(...counts, 1);
    return counts.map((c) => c / top);
  });

  function axisName(axis: number): string {
    return summary.axes?.[axis] ?? `axis ${axis}`;
  }

  function show(v: number | null): string {
    if (v === null) return 'NaN';
    if (!Number.isFinite(v)) return v > 0 ? '∞' : '−∞';
    // Six significant digits, without trailing zeros (1.5, not 1.50000).
    return String(Number(v.toPrecision(6)));
  }

  /** Values in rows of the selection's last axis. */
  const rows = $derived.by(() => {
    if (!window) return [] as { start: number; values: (number | null)[] }[];
    const width = Math.max(window.shape[window.shape.length - 1] ?? 1, 1);
    const out: { start: number; values: (number | null)[] }[] = [];
    let i = 0;
    while (i < window.values.length) {
      const at = window.offset + i;
      const take = Math.min(width - (at % width), window.values.length - i);
      out.push({ start: at, values: window.values.slice(i, i + take) });
      i += take;
    }
    return out;
  });
</script>

<div class="mt-1 rounded border p-1.5 text-[11px]" data-testid="tensor-window">
  {#if fixed > 0}
    <div class="mb-1 flex flex-wrap items-center gap-2">
      {#each { length: fixed } as _, axis (axis)}
        <label class="flex items-center gap-1 text-muted-foreground">
          {axisName(axis)}
          <NumberField
            class="w-16"
            whole
            min={0}
            max={(summary.shape[axis] ?? 1) - 1}
            value={index[axis] ?? 0}
            label="Index of axis {axisName(axis)}"
            testid="tensor-index-{axis}"
            onchange={(v) => {
              index = index.map((x, i) => (i === axis ? v : x));
              offset = 0;
            }}
          />
          <span>/ {summary.shape[axis]}</span>
        </label>
      {/each}
    </div>
  {/if}
  {#if error}
    <div class="text-destructive" data-testid="tensor-window-error">{error}</div>
  {:else if window}
    {@const s = window.statistics}
    <div class="font-mono text-muted-foreground" data-testid="tensor-stats">
      [{window.shape.join(', ')}] · {window.total} elements · min {show(s.min)} · max {show(s.max)} · mean {show(s.mean)} · std {show(s.std_dev)}{#if s.nan > 0} · {s.nan} NaN{/if}{#if s.infinite > 0} · {s.infinite} ∞{/if}
    </div>
    <div class="font-mono text-muted-foreground" data-testid="tensor-layout">
      {summary.element} · {window.storage} · strides [{window.strides.join(', ')}]{#if summary.axes} · axes {summary.axes.join(' ')}{/if} · {summary.bytes} bytes
    </div>
    {#if window.histogram.low !== null}
      <div class="mt-1 flex items-end gap-1" title="Finite elements of the selection in {bars.length} equal bins">
        <span class="font-mono text-muted-foreground">{show(window.histogram.low)}</span>
        <svg viewBox="0 0 {bars.length} 1" preserveAspectRatio="none" class="h-6 w-40" data-testid="tensor-histogram">
          {#each bars as h, i (i)}<rect x={i + 0.1} y={1 - h} width="0.8" height={h} class="fill-current text-primary/70" />{/each}
        </svg>
        <span class="font-mono text-muted-foreground">{show(window.histogram.high)}</span>
      </div>
    {/if}
    {#if fetchMap && window.shape.length === 2}
      <label class="mt-1 flex items-center gap-1">
        <input type="checkbox" bind:checked={showMap} data-testid="tensor-map-toggle" />
        <span title="The selection as grey levels: means of blocks, a picture of numbers and not an image of the scene">Feature map</span>
      </label>
      {#if showMap && map}
        <div class="mt-1" data-testid="tensor-map">
          <canvas bind:this={canvas} class="max-h-48 max-w-full border [image-rendering:pixelated] rounded-md" style="aspect-ratio: {map.cols} / {map.rows}; width: {Math.min(map.cols * 2, 256)}px"></canvas>
          <div class="font-mono text-muted-foreground" data-testid="tensor-map-info">
            {map.height} × {map.width} as {map.rows} × {map.cols} cells of {map.block} × {map.block} · black {show(map.low)} · white {show(map.high)}
          </div>
        </div>
      {/if}
    {/if}
    {#if window.transferred_bytes > 0}
      <div class="text-warning" data-testid="tensor-transfer">{window.transferred_bytes} bytes copied from {summary.device} to read this</div>
    {/if}
    <div class="overflow-x-auto"><table class="mt-1 font-mono" data-testid="tensor-values">
      <tbody>
        {#each rows as row (row.start)}
          <tr>
            <td class="pr-1.5 text-right text-muted-foreground">{row.start}</td>
            {#each row.values as v, i (i)}
              <td class="px-1 text-right">{show(v)}</td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table></div>
    <div class="mt-1 flex items-center gap-2 text-muted-foreground">
      <span data-testid="tensor-range">Elements {window.offset}–{window.offset + window.values.length} of {window.total}</span>
      <span class="ml-auto flex gap-1">
        <Button variant="ghost" size="icon-sm" title="Previous elements" aria-label="Previous elements" disabled={offset === 0} onclick={() => (offset = Math.max(offset - LIMIT, 0))}><ChevronLeft /></Button>
        <Button variant="ghost" size="icon-sm" title="Next elements" aria-label="Next elements" disabled={window.offset + window.values.length >= window.total} data-testid="tensor-next" onclick={() => (offset = offset + LIMIT)}><ChevronRight /></Button>
      </span>
    </div>
  {:else}
    <div class="text-muted-foreground">Reading…</div>
  {/if}
</div>
