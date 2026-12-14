<script lang="ts">
  // A diagnostic plot (ADR 0043), drawn the same way for every type that
  // registers one: series on a left and an optional right axis, horizontal
  // levels, markers told apart by glyph and word as well as colour, a
  // legend that shows and hides series, a readout under the pointer, and
  // zoom on the x axis (wheel; double-click resets). Positions under the
  // pointer and the selected marker are reported through `onfocus`, so a
  // plot placed along an image can be highlighted there.
  import type { Plot } from '$lib/bindings/Plot';
  import type { PlotMarker } from '$lib/bindings/PlotMarker';
  import type { PlotSeries } from '$lib/bindings/PlotSeries';
  import type { PlotSide } from '$lib/bindings/PlotSide';
  import { initiallyVisible, markerGlyph, readout, ticks, usesSide, xExtent, yExtent, type Range, barWidth } from '$lib/viewer/plot';
  import { wheelFactor } from '$lib/viewer/transform';

  let {
    plot,
    onfocus,
  }: {
    plot: Plot;
    /** A position on the x axis (the pointer's, or the selected marker's) and the selected marker. */
    onfocus?: (x: number | null, marker: PlotMarker | null) => void;
  } = $props();

  const WIDTH = 320;
  const HEIGHT = 180;
  const M = { left: 40, right: 40, top: 8, bottom: 26 };
  const W = WIDTH - M.left - M.right;
  const H = HEIGHT - M.top - M.bottom;
  // Okabe–Ito: distinguishable with the common colour-vision deficiencies.
  const PALETTE = ['#0072B2', '#E69F00', '#009E73', '#CC79A7', '#56B4E9', '#D55E00', '#F0E442'];

  let visible = $state(new Set<string>());
  let zoom = $state<Range | null>(null);
  let cursor = $state<number | null>(null);
  let selected = $state<number | null>(null);

  // A new plot starts with its own visible series, unzoomed.
  $effect(() => {
    visible = initiallyVisible(plot);
    zoom = null;
    selected = null;
    cursor = null;
  });

  const full = $derived(xExtent(plot));
  const xr = $derived(zoom ?? full);
  const left = $derived(yExtent(plot, 'left', visible, xr));
  const right = $derived(yExtent(plot, 'right', visible, xr));
  const hasRight = $derived(plot.y2_axis !== undefined && usesSide(plot, 'right', visible));

  const sx = (x: number) => M.left + ((x - xr.min) / (xr.max - xr.min)) * W;
  const sy = (y: number, side: PlotSide = 'left') => {
    const r = side === 'right' ? right : left;
    return M.top + H - ((y - r.min) / (r.max - r.min)) * H;
  };
  const invert = (px: number) => xr.min + ((px - M.left) / W) * (xr.max - xr.min);
  const colour = (i: number) => PALETTE[i % PALETTE.length];
  const fmt = (v: number) => (Math.abs(v) >= 1000 || (Math.abs(v) < 0.01 && v !== 0) ? v.toExponential(2) : Number(v.toFixed(2)).toString());

  /** The samples of a series within the zoomed range. */
  const samples = (s: PlotSeries) => s.x.flatMap((x, k) => (s.y[k] === null || s.y[k] === undefined || x < xr.min || x > xr.max ? [] : [{ x, y: s.y[k] }]));

  /** Each visible series as polyline segments, broken at gaps, within the zoomed range. */
  const paths = $derived(
    plot.series.map((s, i) => {
      const segments: string[] = [];
      let current: string[] = [];
      s.x.forEach((x, k) => {
        const y = s.y[k];
        if (y === null || y === undefined || x < xr.min || x > xr.max) {
          if (current.length > 0) segments.push(current.join(' '));
          current = [];
          return;
        }
        current.push(`${sx(x).toFixed(1)},${sy(y, s.side ?? 'left').toFixed(1)}`);
      });
      if (current.length > 0) segments.push(current.join(' '));
      return { series: s, colour: colour(i), segments, dashed: (s.side ?? 'left') === 'right' };
    }),
  );
  const markers = $derived((plot.markers ?? []).map((m, i) => ({ m, i, ...markerGlyph(m.state) })));
  const reading = $derived(cursor === null ? [] : readout(plot, cursor, visible));
  const decimated = $derived(plot.series.filter((s) => s.decimated_from !== undefined && s.decimated_from !== null));

  function report() {
    const marker = selected === null ? null : (plot.markers?.[selected] ?? null);
    onfocus?.(cursor ?? marker?.x ?? null, marker);
  }

  function move(event: PointerEvent) {
    const box = (event.currentTarget as SVGElement).getBoundingClientRect();
    const px = ((event.clientX - box.left) / box.width) * WIDTH;
    cursor = px < M.left || px > M.left + W ? null : invert(px);
    report();
  }

  function leave() {
    cursor = null;
    report();
  }

  function wheel(event: WheelEvent) {
    event.preventDefault();
    const box = (event.currentTarget as SVGElement).getBoundingClientRect();
    const at = invert(((event.clientX - box.left) / box.width) * WIDTH);
    const factor = 1 / wheelFactor(event);
    const min = Math.max(full.min, at - (at - xr.min) * factor);
    const max = Math.min(full.max, at + (xr.max - at) * factor);
    zoom = max - min >= (full.max - full.min) * 0.999 ? null : { min, max };
  }

  function select(i: number) {
    selected = selected === i ? null : i;
    report();
  }

  function toggle(id: string) {
    const next = new Set(visible);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    visible = next;
  }

  const axisLabel = (axis: { label: string; unit?: string | null } | undefined) => (axis ? `${axis.label}${axis.unit ? ` (${axis.unit})` : ''}` : '');
</script>

<figure class="m-0 flex flex-col gap-1 text-[11px]" data-testid="plot">
  <figcaption class="flex items-center gap-1 font-medium" data-testid="plot-title">
    {plot.title}
    {#if zoom}
      <button type="button" class="ml-auto rounded border px-1 text-muted-foreground" data-testid="plot-reset-zoom" onclick={() => (zoom = null)}>Reset zoom</button>
    {/if}
  </figcaption>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <svg
    width={WIDTH}
    height={HEIGHT}
    viewBox="0 0 {WIDTH} {HEIGHT}"
    class="rounded-sm bg-background"
    role="img"
    aria-label={plot.title}
    onpointermove={move}
    onpointerleave={leave}
    onwheel={wheel}
    ondblclick={() => (zoom = null)}
  >
    <rect x={M.left} y={M.top} width={W} height={H} fill="none" stroke="var(--color-border)" />
    {#each ticks(xr) as t (t)}
      <line x1={sx(t)} x2={sx(t)} y1={M.top + H} y2={M.top + H + 3} stroke="currentColor" opacity="0.5" />
      <text x={sx(t)} y={M.top + H + 12} text-anchor="middle" fill="currentColor" opacity="0.7">{fmt(t)}</text>
    {/each}
    {#each ticks(left, 4) as t (t)}
      <text x={M.left - 3} y={sy(t) + 3} text-anchor="end" fill="currentColor" opacity="0.7">{fmt(t)}</text>
    {/each}
    {#if hasRight}
      {#each ticks(right, 4) as t (t)}
        <text x={M.left + W + 3} y={sy(t, 'right') + 3} fill="currentColor" opacity="0.7">{fmt(t)}</text>
      {/each}
    {/if}
    <text x={M.left + W / 2} y={HEIGHT - 2} text-anchor="middle" fill="currentColor" data-testid="plot-x-axis">{axisLabel(plot.x_axis)}</text>
    {#each plot.levels ?? [] as level, i (i)}
      {#if (level.side ?? 'left') === 'left' || hasRight}
        <line
          x1={M.left}
          x2={M.left + W}
          y1={sy(level.value, level.side ?? 'left')}
          y2={sy(level.value, level.side ?? 'left')}
          stroke="currentColor"
          stroke-dasharray="2 3"
          opacity="0.6"
          data-testid="plot-level-{i}"
        ><title>{level.label}: {fmt(level.value)}</title></line>
      {/if}
    {/each}
    <g>
      {#each paths as path (path.series.id)}
        {@const side = path.series.side ?? 'left'}
        {#if !visible.has(path.series.id)}
          <!-- hidden in the legend -->
        {:else if path.series.kind === 'points'}
          <g fill={path.colour} fill-opacity="0.7" data-testid="plot-series-{path.series.id}">
            {#each samples(path.series) as p, k (k)}<circle cx={sx(p.x)} cy={sy(p.y, side)} r="1.75" />{/each}
          </g>
        {:else if path.series.kind === 'bars'}
          {@const width = Math.max(1, sx(xr.min + barWidth(path.series)) - M.left)}
          <g fill={path.colour} fill-opacity="0.7" data-testid="plot-series-{path.series.id}">
            {#each samples(path.series) as p, k (k)}
              <rect x={sx(p.x) - width / 2} {width} y={Math.min(sy(p.y, side), sy(0, side))} height={Math.max(0.5, Math.abs(sy(p.y, side) - sy(0, side)))} />
            {/each}
          </g>
        {:else}
          {#each path.segments as points, k (k)}
            <polyline
              {points}
              fill="none"
              stroke={path.colour}
              stroke-width="1.25"
              stroke-dasharray={path.dashed ? '4 2' : undefined}
              data-testid="plot-series-{path.series.id}"
            />
          {/each}
        {/if}
      {/each}
    </g>
    {#each markers as { m, i, glyph, word } (i)}
      {#if m.x >= xr.min && m.x <= xr.max}
        {@const x = sx(m.x)}
        {@const y = m.y === undefined || m.y === null ? M.top + 10 : sy(m.y, m.side ?? 'left')}
        <g data-testid="plot-marker-{i}" data-state={m.state} class:opacity-100={selected === i}>
          {#if m.state === 'expected'}
            <line x1={x} x2={x} y1={M.top} y2={M.top + H} stroke="currentColor" stroke-dasharray="1 2" />
          {/if}
          <text
            {x}
            y={y + 3}
            text-anchor="middle"
            font-size={selected === i ? 13 : 10}
            font-weight={selected === i ? 'bold' : 'normal'}
            fill={m.state === 'accepted' ? 'var(--color-success)' : m.state === 'rejected' ? 'var(--color-destructive)' : 'currentColor'}
          >{glyph}<title>{m.label} — {word}{m.detail ? `: ${m.detail}` : ''}</title></text>
        </g>
      {/if}
    {/each}
    {#if cursor !== null}
      <line x1={sx(cursor)} x2={sx(cursor)} y1={M.top} y2={M.top + H} stroke="currentColor" opacity="0.4" data-testid="plot-cursor" />
    {/if}
  </svg>
  <div class="flex flex-wrap gap-x-2 gap-y-0.5 text-muted-foreground">
    <span>{axisLabel(plot.y_axis)}{hasRight ? ` · right: ${axisLabel(plot.y2_axis)} (dashed)` : ''}</span>
  </div>
  <div class="flex flex-wrap gap-x-2 gap-y-0.5" data-testid="plot-legend">
    {#each paths as path (path.series.id)}
      <label class="flex items-center gap-1">
        <input type="checkbox" checked={visible.has(path.series.id)} onchange={() => toggle(path.series.id)} data-testid="plot-legend-{path.series.id}" />
        <span class="inline-block h-0.5 w-3" style="background:{path.colour}"></span>{path.series.label}{(path.series.side ?? 'left') === 'right' ? ' (right)' : ''}
      </label>
    {/each}
  </div>
  <div class="min-h-3 font-mono text-muted-foreground" data-testid="plot-readout">
    {#if reading.length > 0}
      x {fmt(reading[0]?.x ?? 0)}{plot.x_axis.unit ? ` ${plot.x_axis.unit}` : ''}:
      {#each reading as r (r.id)}<span class="mr-1.5">{r.label} {r.y === null ? '—' : fmt(r.y)}{r.unit ? ` ${r.unit}` : ''}</span>{/each}
    {/if}
  </div>
  {#if decimated.length > 0}
    <div class="text-muted-foreground" data-testid="plot-decimated">
      Display decimated: {decimated.map((s) => `${s.label} ${s.decimated_from} points`).join(', ')}; the value keeps every point.
    </div>
  {/if}
  {#if markers.length > 0}
    <ul class="m-0 flex list-none flex-col gap-0.5 p-0" data-testid="plot-markers">
      {#each markers as { m, i, glyph, word } (i)}
        <li>
          <button
            type="button"
            class="w-full rounded px-1 text-left hover:bg-accent"
            class:bg-accent={selected === i}
            aria-pressed={selected === i}
            data-testid="plot-marker-row-{i}"
            data-state={m.state}
            onclick={() => select(i)}
          >
            <span class:text-success={m.state === 'accepted'} class:text-destructive={m.state === 'rejected'}>{glyph} {word}</span>
            · {m.label} at {fmt(m.x)}{plot.x_axis.unit ? ` ${plot.x_axis.unit}` : ''}{m.detail ? ` — ${m.detail}` : ''}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</figure>
