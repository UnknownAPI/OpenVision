<script lang="ts">
  // A bounded look into a tensor output of the last run (ADR 0056).
  //
  // Generic: driven by the tensor's summary (shape, axis names). The leading
  // axes are fixed by index (a batch, a channel), the backend computes the
  // statistics of what remains and returns at most `limit` elements; nothing
  // else is transferred. Values are shown as numbers in rows of the last
  // axis, never drawn as if they were an image.
  import type { TensorSummary } from '$lib/bindings/TensorSummary';
  import type { TensorWindow } from '$lib/bindings/TensorWindow';

  const LIMIT = 64;

  let {
    summary,
    fetch,
    run,
  }: {
    summary: TensorSummary;
    /** Asks the backend for a window. */
    fetch: (index: number[], offset: number, limit: number) => Promise<TensorWindow>;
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

<div class="mt-1 rounded border p-1.5 text-[10px]" data-testid="tensor-window">
  {#if fixed > 0}
    <div class="mb-1 flex flex-wrap items-center gap-2">
      {#each { length: fixed } as _, axis (axis)}
        <label class="flex items-center gap-1 text-muted-foreground">
          {axisName(axis)}
          <input
            type="number"
            class="w-12 rounded border bg-background px-1 font-mono"
            min="0"
            max={(summary.shape[axis] ?? 1) - 1}
            value={index[axis] ?? 0}
            data-testid="tensor-index-{axis}"
            onchange={(event) => {
              const v = Math.min(Math.max(Math.trunc(Number(event.currentTarget.value)) || 0, 0), (summary.shape[axis] ?? 1) - 1);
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
    {#if window.transferred_bytes > 0}
      <div class="text-warning" data-testid="tensor-transfer">{window.transferred_bytes} bytes copied from {summary.device} to read this</div>
    {/if}
    <table class="mt-1 font-mono" data-testid="tensor-values">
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
    </table>
    <div class="mt-1 flex items-center gap-2 text-muted-foreground">
      <span data-testid="tensor-range">elements {window.offset}–{window.offset + window.values.length} of {window.total}</span>
      <button class="underline disabled:no-underline disabled:opacity-50" disabled={offset === 0} onclick={() => (offset = Math.max(offset - LIMIT, 0))}>previous</button>
      <button
        class="underline disabled:no-underline disabled:opacity-50"
        disabled={window.offset + window.values.length >= window.total}
        data-testid="tensor-next"
        onclick={() => (offset = offset + LIMIT)}>next</button
      >
    </div>
  {:else}
    <div class="text-muted-foreground">reading…</div>
  {/if}
</div>
