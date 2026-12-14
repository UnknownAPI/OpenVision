<script lang="ts">
  // A diagnostic plot (ADR 0043), drawn the same way for every type that
  // registers one: series on a left and an optional right axis, horizontal
  // levels, markers told apart by glyph and word as well as colour, a
  // legend that shows and hides series, a readout under the pointer, and
  // zoom on the x axis (Ctrl and the wheel; a drag moves along, a double-click resets).
  // A dot or a bar can be chosen (`onpoint`), and a limit moved by hand
  // (`cut`): what either means is up to who shows the plot. Positions under the
  // pointer and the selected marker are reported through `onfocus`, so a
  // plot placed along an image can be highlighted there.
  import Check from '@lucide/svelte/icons/check';
  import Copy from '@lucide/svelte/icons/copy';
  import type { Plot } from '$lib/bindings/Plot';
  import type { PlotMarker } from '$lib/bindings/PlotMarker';
  import type { PlotSeries } from '$lib/bindings/PlotSeries';
  import type { PlotSide } from '$lib/bindings/PlotSide';
  import { asTable, barWidth, initiallyVisible, markerGlyph, pointUnder, readout, ticks, usesSide, xExtent, yExtent, type PlotPoint, type Range } from '$lib/viewer/plot';
  import { wheelFactor } from '$lib/viewer/transform';

  let {
    plot,
    onfocus,
    onpoint,
    chosen = null,
    cut,
    span,
    marks = [],
  }: {
    plot: Plot;
    /** A position on the x axis (the pointer's, or the selected marker's) and the selected marker. */
    onfocus?: (x: number | null, marker: PlotMarker | null) => void;
    /** A dot or a bar was chosen. */
    onpoint?: (point: PlotPoint) => void;
    chosen?: PlotPoint | null;
    /** What the x axis covers although not all of it is there yet: it stands still while numbers come in. */
    span?: Range;
    /** Places on the x axis that mean something. */
    marks?: { x: number; label: string }[];
    /** A limit on the x axis that the hand moves; who shows the plot says where it may stand. */
    cut?: { at: number; label: string; move: (x: number) => void; step: (by: 1 | -1) => void };
  } = $props();

  /** As wide as there is room for, within what can be read. */
  let room = $state(0);
  const WIDTH = $derived(room > 0 ? Math.round(Math.min(560, Math.max(240, room))) : 320);
  const HEIGHT = $derived(Math.round(Math.min(260, Math.max(180, WIDTH * 0.46))));
  const M = { left: 40, right: 40, top: 8, bottom: 26 };
  const W = $derived(WIDTH - M.left - M.right);
  const H = $derived(HEIGHT - M.top - M.bottom);
  /** How many colours there are; further series are told apart by their names. */
  const COLOURS = 8;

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

  const full = $derived(span ?? xExtent(plot));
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
  const colour = (i: number) => (i < COLOURS ? `var(--plot-${i + 1})` : 'var(--muted-foreground)');
  const digits = (v: number, least: number, behind: number) => (Math.abs(v) >= 1e5 || (Math.abs(v) < 1e-4 && v !== 0) ? v.toExponential(2) : Number(v.toPrecision(Math.max(least, Math.floor(Math.log10(Math.abs(v) || 1)) + 1 + behind))).toString());
  /** Along an axis: short. */
  const fmt = (v: number) => digits(v, 3, 1);
  /** A value that is read: two places behind the point, more for a small one. */
  const exact = (v: number) => digits(v, 4, 2);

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

  const placed = (x: number, y: number, side: PlotSide) => ({ x: sx(x), y: sy(y, side) });
  const within = (event: PointerEvent | MouseEvent) => {
    const box = svg!.getBoundingClientRect();
    return { x: ((event.clientX - box.left) / (box.width || WIDTH)) * WIDTH, y: ((event.clientY - box.top) / (box.height || HEIGHT)) * HEIGHT };
  };
  let svg = $state<SVGSVGElement>();
  /** The dot or bar under the pointer, where one can be chosen. */
  let under = $state<PlotPoint | null>(null);
  let held: { what: 'cut' | 'along'; x: number; range: Range; moved: boolean } | null = null;

  function down(event: PointerEvent): void {
    if (event.button !== 0) return;
    const at = within(event);
    const on = cut !== undefined && Math.abs(at.x - sx(cut.at)) <= 8;
    if (!on && !zoom) return;
    cursor = null;
    held = { what: on ? 'cut' : 'along', x: at.x, range: xr, moved: false };
    svg?.setPointerCapture?.(event.pointerId);
    event.preventDefault();
  }
  function move(event: PointerEvent) {
    const at = within(event);
    if (held?.what === 'cut') {
      cut?.move(Math.min(xr.max, Math.max(xr.min, invert(at.x))));
      return;
    }
    if (held) {
      const by = ((at.x - held.x) / W) * (held.range.max - held.range.min);
      if (!held.moved && Math.abs(at.x - held.x) < 3) return;
      held.moved = true;
      // Not beyond what there is.
      const to = Math.max(full.min - held.range.min, Math.min(full.max - held.range.max, -by));
      zoom = { min: held.range.min + to, max: held.range.max + to };
      return;
    }
    cursor = at.x < M.left || at.x > M.left + W ? null : invert(at.x);
    under = onpoint && cursor !== null ? pointUnder(plot, visible, at, placed) : null;
    report();
  }
  let dragged = false;
  function up(): void {
    dragged = held !== null && (held.moved || held.what === 'cut');
    held = null;
  }
  function press(event: MouseEvent): void {
    if (!dragged) {
      const point = onpoint ? pointUnder(plot, visible, within(event), placed) : null;
      if (point) onpoint?.(point);
    }
    dragged = false;
  }

  function leave() {
    if (held) return;
    cursor = null;
    under = null;
    report();
  }
  const pointOf = (p: PlotPoint | null) => {
    const s = p ? plot.series.find((one) => one.id === p.series) : undefined;
    const [x, y] = [s?.x[p?.index ?? -1], s?.y[p?.index ?? -1]];
    return s && visible.has(s.id) && x !== undefined && y !== undefined && y !== null && x >= xr.min && x <= xr.max ? { x, y, side: s.side ?? ('left' as PlotSide), series: s } : null;
  };
  const marked = $derived([pointOf(chosen), pointOf(under)].filter((p) => p !== null));

  let copied = $state(false);
  async function copy(): Promise<void> {
    await navigator.clipboard.writeText(asTable(plot));
    copied = true;
    setTimeout(() => (copied = false), 1200);
  }

  function wheel(event: WheelEvent) {
    // The page goes on scrolling over a plot that is not looked into.
    if (!event.ctrlKey && !event.metaKey && !zoom) return;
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

<figure class="group/plot m-0 flex min-w-0 flex-col gap-1 text-[11px]" data-testid="plot" bind:clientWidth={room}>
  <figcaption class="flex h-5 items-center gap-1 font-medium" style="max-width:{WIDTH}px" data-testid="plot-title">
    <span class="truncate" title={plot.title}>{plot.title}</span>
    {#if zoom}
      <button type="button" class="ml-auto rounded-md px-1.5 py-0.5 text-muted-foreground hover:bg-accent hover:text-foreground" title="Or double-click" data-testid="plot-reset-zoom" onclick={() => (zoom = null)}>Show all</button>
    {/if}
    <button type="button" class="{zoom ? '' : 'ml-auto'} rounded-md p-1 text-muted-foreground opacity-0 group-hover/plot:opacity-100 hover:bg-accent hover:text-foreground focus-visible:opacity-100" aria-label="Copy the numbers" title="Copy the numbers, to paste them into a table" onclick={copy} data-testid="plot-copy">{#if copied}<Check class="size-3" />{:else}<Copy class="size-3" />{/if}</button>
  </figcaption>
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <svg
    bind:this={svg}
    width={WIDTH}
    height={HEIGHT}
    viewBox="0 0 {WIDTH} {HEIGHT}"
    class="max-w-full rounded-md {under ? 'cursor-pointer' : zoom ? 'cursor-grab' : ''}"
    role="img"
    aria-label={plot.title}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onclick={press}
    onpointerleave={leave}
    onwheel={wheel}
    ondblclick={() => (zoom = null)}
  >
    <line x1={M.left} x2={M.left + W} y1={M.top + H} y2={M.top + H} stroke="currentColor" opacity="0.35" />
    {#each ticks(xr, Math.max(3, Math.round(W / 70))) as t (t)}
      <line x1={sx(t)} x2={sx(t)} y1={M.top + H} y2={M.top + H + 3} stroke="currentColor" opacity="0.5" />
      <text x={sx(t)} y={M.top + H + 12} text-anchor="middle" fill="currentColor" opacity="0.7">{fmt(t)}</text>
    {/each}
    {#each ticks(left, 4) as t (t)}
      <line x1={M.left} x2={M.left + W} y1={sy(t)} y2={sy(t)} stroke="var(--color-border)" />
      <text x={M.left - 3} y={sy(t) + 3} text-anchor="end" fill="currentColor" opacity="0.7">{fmt(t)}</text>
    {/each}
    {#if hasRight}
      {#each ticks(right, 4) as t (t)}
        <text x={M.left + W + 3} y={sy(t, 'right') + 3} fill="currentColor" opacity="0.7">{fmt(t)}</text>
      {/each}
    {/if}
    {#each marks.filter((m) => m.x >= xr.min && m.x <= xr.max) as m, i (i)}
      <line x1={sx(m.x)} x2={sx(m.x)} y1={M.top} y2={M.top + H} stroke="currentColor" stroke-dasharray="2 3" opacity="0.45" />
      <text x={sx(m.x) + (sx(m.x) > M.left + W * 0.7 ? -4 : 4)} y={M.top + 9} text-anchor={sx(m.x) > M.left + W * 0.7 ? 'end' : 'start'} class="fill-current text-[10px]" opacity="0.7" data-testid="plot-mark">{m.label}</text>
    {/each}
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
        ><title>{level.label}: {exact(level.value)}</title></line>
      {/if}
    {/each}
    <g>
      {#each paths as path (path.series.id)}
        {@const side = path.series.side ?? 'left'}
        {#if !visible.has(path.series.id)}
          <!-- hidden in the legend -->
        {:else if path.series.kind === 'points'}
          <g fill={path.colour} data-testid="plot-series-{path.series.id}">
            {#each samples(path.series) as p, k (k)}<circle cx={sx(p.x)} cy={sy(p.y, side)} r={onpoint ? 3.5 : 2} stroke="var(--panel)" stroke-width={onpoint ? 1 : 0} />{/each}
          </g>
        {:else if path.series.kind === 'bars'}
          {@const width = Math.min(W / 6, Math.max(1, sx(xr.min + barWidth(path.series)) - M.left))}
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
              stroke-width="1.75"
              stroke-linejoin="round"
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
      {#each reading as r (r.id)}
        {@const s = plot.series.find((one) => one.id === r.id)}
        {#if s?.kind === 'line' && r.y !== null && r.x >= xr.min && r.x <= xr.max}<circle cx={sx(r.x)} cy={sy(r.y, s.side ?? 'left')} r="3" fill={colour(plot.series.indexOf(s))} stroke="var(--panel)" stroke-width="1.5" />{/if}
      {/each}
    {/if}
    {#each marked as p, i (i)}<circle cx={sx(p.x)} cy={sy(p.y, p.side)} r="6.5" fill="none" stroke="currentColor" stroke-width="1.5" data-testid="plot-chosen" />{/each}
    {#if cut && cut.at >= xr.min && cut.at <= xr.max}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <g
        class="cut cursor-ew-resize outline-none"
        role="slider"
        tabindex="0"
        aria-label={cut.label}
        aria-valuenow={cut.at}
        aria-valuemin={full.min}
        aria-valuemax={full.max}
        onkeydown={(e) => {
          const by = e.key === 'ArrowRight' || e.key === 'ArrowUp' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowDown' ? -1 : null;
          if (by === null) return;
          e.preventDefault();
          e.stopPropagation();
          cut?.step(by);
        }}
        data-testid="plot-cut"
      >
        <rect x={sx(cut.at) - 8} y={M.top} width="16" height={H} fill="transparent" />
        <line x1={sx(cut.at)} x2={sx(cut.at)} y1={M.top} y2={M.top + H} stroke="var(--primary)" stroke-width="1.5" />
        <rect class="grip" x={sx(cut.at) - 4} y={M.top + H / 2 - 9} width="8" height="18" rx="4" fill="var(--panel)" stroke="var(--primary)" stroke-width="1.5" />
      </g>
    {/if}
  </svg>
  <div class="flex flex-wrap gap-x-2 gap-y-0.5 text-muted-foreground">
    <span>{axisLabel(plot.y_axis)}{hasRight ? ` · right: ${axisLabel(plot.y2_axis)} (dashed)` : ''}</span>
  </div>
  <div class="flex flex-wrap gap-x-2 gap-y-0.5" class:hidden={plot.series.length < 2} data-testid="plot-legend">
    {#each paths as path (path.series.id)}
      <label class="flex items-center gap-1">
        <input type="checkbox" checked={visible.has(path.series.id)} onchange={() => toggle(path.series.id)} data-testid="plot-legend-{path.series.id}" />
        <span class="inline-block h-0.5 w-3" style="background:{path.colour}"></span>{path.series.label}{(path.series.side ?? 'left') === 'right' ? ' (right)' : ''}
      </label>
    {/each}
  </div>
  <div class="h-4 overflow-hidden font-mono leading-4 text-ellipsis whitespace-nowrap text-muted-foreground" data-testid="plot-readout">
    {#if under && marked.at(-1)}
      {@const p = marked.at(-1)!}
      {p.series.label}: x {p.x}{plot.x_axis.unit ? ` ${plot.x_axis.unit}` : ''}, {p.y}{(p.side === 'right' ? plot.y2_axis : plot.y_axis)?.unit ? ` ${(p.side === 'right' ? plot.y2_axis : plot.y_axis)!.unit}` : ''}
    {:else if reading.length > 0}
      x {exact(reading[0]?.x ?? 0)}{plot.x_axis.unit ? ` ${plot.x_axis.unit}` : ''}:
      {#each reading as r (r.id)}<span class="mr-1.5">{r.label} {r.y === null ? '—' : exact(r.y)}{r.unit ? ` ${r.unit}` : ''}</span>{/each}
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
            · {m.label} at {exact(m.x)}{plot.x_axis.unit ? ` ${plot.x_axis.unit}` : ''}{m.detail ? ` — ${m.detail}` : ''}
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</figure>

<style>
  .cut:focus-visible .grip {
    stroke-width: 3;
  }
</style>
