<script lang="ts">
  // The picture with what was found in it. Wheel zooms to the pointer, drag
  // moves, double click fits. The zone is changed by hand: the hand moves it,
  // letting go is one step.
  import Layers from '@lucide/svelte/icons/layers';
  import Maximize from '@lucide/svelte/icons/maximize';
  import Pencil from '@lucide/svelte/icons/pencil';
  import { onMount } from 'svelte';
  import { graph } from './graph.svelte';
  import { picture, runs, type P } from './runs.svelte';
  import { zone } from './zone.svelte';
  import { view } from './view.svelte';

  let { tools = true, edit = $bindable(false) }: { tools?: boolean; edit?: boolean } = $props();
  let host: HTMLDivElement;
  let paper: HTMLCanvasElement;
  let at = $state({ x: 0, y: 0, k: 1 });
  let size = $state({ w: 640, h: 480 });
  let layers = $state({ zones: true, edges: true, defects: true });
  let showLayers = $state(false);
  let cursor = $state<{ x: number; y: number; v: number } | null>(null);
  let pixels: ImageData | null = null;
  const o = $derived(runs.current.outputs);

  $effect(() => {
    const wanted = runs.sample;
    void picture(wanted).then((c) => {
      if (wanted !== runs.sample || !paper) return;
      const ctx = paper.getContext('2d', { willReadFrequently: true })!;
      ctx.drawImage(c, 0, 0);
      pixels = ctx.getImageData(0, 0, c.width, c.height);
    });
  });
  function fit() {
    const r = host.getBoundingClientRect();
    const k = Math.min(r.width / size.w, r.height / size.h) * 0.96;
    at = { k, x: (r.width - size.w * k) / 2, y: (r.height - size.h * k) / 2 };
  }
  let touched = false;
  onMount(() => {
    const watch = new ResizeObserver(() => { if (!touched) fit(); });
    watch.observe(host);
    return () => watch.disconnect();
  });
  function wheel(e: WheelEvent) {
    e.preventDefault();
    touched = true;
    const r = host.getBoundingClientRect();
    const [x, y] = [e.clientX - r.left, e.clientY - r.top];
    const k = Math.min(24, Math.max(0.2, at.k * Math.exp(-e.deltaY * 0.0015)));
    at = { k, x: x - ((x - at.x) * k) / at.k, y: y - ((y - at.y) * k) / at.k };
  }
  const point = (e: PointerEvent): P => { const r = host.getBoundingClientRect(); return { x: (e.clientX - r.left - at.x) / at.k, y: (e.clientY - r.top - at.y) / at.k }; };

  let drag: { by: 'view' | 'move' | 'turn' | { sx: number; sy: number }; from: P; was: typeof at; zone: typeof zone.box } | null = $state(null);
  function down(e: PointerEvent, by: 'view' | 'move' | 'turn' | { sx: number; sy: number }) {
    if (e.button !== 0 && e.button !== 1) return;
    e.stopPropagation();
    host.setPointerCapture(e.pointerId);
    drag = { by, from: by === 'view' ? { x: e.clientX, y: e.clientY } : point(e), was: { ...at }, zone: { ...zone.box } };
  }
  function move(e: PointerEvent) {
    const p = point(e);
    const [px, py] = [Math.floor(p.x), Math.floor(p.y)];
    cursor = pixels && px >= 0 && py >= 0 && px < size.w && py < size.h ? { x: px, y: py, v: pixels.data[(py * size.w + px) * 4]! } : null;
    if (!drag) return;
    if (drag.by === 'view') { touched = true; at = { ...drag.was, x: drag.was.x + e.clientX - drag.from.x, y: drag.was.y + e.clientY - drag.from.y }; return; }
    zone.box = zone.moved(drag.zone, drag.by, drag.from, p, e.shiftKey, e.altKey);
  }
  function up() {
    if (drag && drag.by !== 'view' && JSON.stringify(drag.zone) !== JSON.stringify(zone.box)) graph.commit('Change Surface Zone', {});
    drag = null;
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape' && drag) { if (drag.by !== 'view') zone.box = drag.zone; else at = drag.was; drag = null; e.stopPropagation(); }
    else if (edit && e.key.startsWith('Arrow')) {
      e.preventDefault();
      const n = e.shiftKey ? 10 : 1;
      zone.box = { ...zone.box, x: zone.box.x + (e.key === 'ArrowRight' ? n : e.key === 'ArrowLeft' ? -n : 0), y: zone.box.y + (e.key === 'ArrowDown' ? n : e.key === 'ArrowUp' ? -n : 0) };
    }
  }
  const px = $derived(1 / at.k);
  const line = (l: { origin: P; direction: P }) => ({ x1: l.origin.x - l.direction.x * 160, y1: l.origin.y - l.direction.y * 160, x2: l.origin.x + l.direction.x * 160, y2: l.origin.y + l.direction.y * 160 });
  const HANDLES = [-1, 0, 1].flatMap((sx) => [-1, 0, 1].map((sy) => ({ sx, sy }))).filter((h) => h.sx || h.sy);
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="view" class:panning={drag?.by === 'view'} bind:this={host} role="application" aria-label="Picture" tabindex="0" data-testid="picture"
  onwheel={wheel} onpointerdown={(e) => down(e, 'view')} onpointermove={move} onpointerup={up} onpointercancel={up} onpointerleave={() => (cursor = null)} ondblclick={() => { touched = false; fit(); }} onkeydown={key}>
  <div class="paper" style:transform="translate({at.x}px, {at.y}px) scale({at.k})">
    <canvas bind:this={paper} width={size.w} height={size.h} style:image-rendering={at.k > 2 ? 'pixelated' : 'auto'}></canvas>
    <svg width={size.w} height={size.h} style:--px={px}>
      {#if layers.edges}
        {#if o.top_edge}<line {...line(o.top_edge)} class="found" />{/if}
        {#if o.bottom_edge}<line {...line(o.bottom_edge)} class="found" />{/if}
        {#if o.hole}<circle cx={o.hole.center.x} cy={o.hole.center.y} r={o.hole.radius} class="found" class:wrong={!o.hole_ok} />{/if}
        {#each [...(o.bead_samples ?? []), ...(o.slot_samples ?? [])] as s, i (i)}{#if s.first && s.second}<line x1={s.first.x} y1={s.first.y} x2={s.second.x} y2={s.second.y} class="found" class:wrong={!s.within} />{:else}<circle cx={s.position.x} cy={s.position.y} r={3 * px} class="wrong" />{/if}{/each}
        {#each o.screws ?? [] as s (s.index)}<rect x={s.region.center.x - 11} y={s.region.center.y - 11} width="22" height="22" class="found" class:wrong={s.state !== 'present'} transform="rotate({s.region.angle ?? 0} {s.region.center.x} {s.region.center.y})" />{/each}
      {/if}
      {#if layers.defects}
        {#each o.defects ?? [] as d, i (i)}
          {@const b = d.region.bounds}
          <rect x={b.center.x - b.width / 2 - 4} y={b.center.y - b.height / 2 - 4} width={b.width + 8} height={b.height + 8} class="defect" rx={2 * px} />
          <text x={b.center.x + b.width / 2 + 8} y={b.center.y - b.height / 2 + 4} font-size={11 * px} stroke-width={3 * px} class="label">{d.kind.replaceAll('_', ' ')} {d.region.area} px²</text>
        {/each}
      {/if}
      {#if layers.zones}
        <g transform="translate({zone.box.x} {zone.box.y}) rotate({zone.box.angle})">
          <rect x={-zone.box.w / 2} y={-zone.box.h / 2} width={zone.box.w} height={zone.box.h} class="zone" class:edit role="presentation" onpointerdown={(e) => edit && down(e, 'move')} />
          {#if edit}
            <line x1="0" y1={-zone.box.h / 2} x2="0" y2={-zone.box.h / 2 - 22 * px} class="zone" />
            <circle cx="0" cy={-zone.box.h / 2 - 22 * px} r={5 * px} class="handle turn" role="presentation" onpointerdown={(e) => down(e, 'turn')} />
            {#each HANDLES as h (`${h.sx}${h.sy}`)}
              <rect x={(h.sx * zone.box.w) / 2 - 4 * px} y={(h.sy * zone.box.h) / 2 - 4 * px} width={8 * px} height={8 * px} class="handle" data-handle="{h.sx},{h.sy}" style:cursor={h.sx === 0 ? 'ns-resize' : h.sy === 0 ? 'ew-resize' : h.sx === h.sy ? 'nwse-resize' : 'nesw-resize'} role="presentation" onpointerdown={(e) => down(e, h)} />
            {/each}
          {/if}
        </g>
      {/if}
    </svg>
  </div>
  {#if drag && drag.by !== 'view'}
    <div class="says" style:left="{at.x + (zone.box.x + zone.box.w / 2) * at.k + 14}px" style:top="{at.y + (zone.box.y - zone.box.h / 2) * at.k}px">
      {drag.by === 'turn' ? `${zone.box.angle.toFixed(1)}°` : drag.by === 'move' ? `${zone.box.x.toFixed(1)}, ${zone.box.y.toFixed(1)}` : `${zone.box.w.toFixed(1)} × ${zone.box.h.toFixed(1)} px`}
    </div>
  {/if}
  {#if tools}
    <div class="bar float" role="toolbar" aria-label="Picture" tabindex="-1" onpointerdown={(e) => e.stopPropagation()}>
      <button class="icon" title="Fit (double click)" aria-label="Fit" onclick={() => { touched = false; fit(); }}><Maximize /></button>
      <button class="icon" class:on={edit} title="Change the zone by hand" aria-label="Change the zone" aria-pressed={edit} onclick={() => (edit = !edit)} data-testid="edit-zone"><Pencil /></button>
      <button class="icon" class:on={showLayers} title="What is drawn over the picture" aria-label="Layers" aria-expanded={showLayers} onclick={() => (showLayers = !showLayers)}><Layers /></button>
      {#if showLayers}
        <div class="layers">
          {#each Object.keys(layers) as k (k)}<label class="row"><input type="checkbox" bind:checked={layers[k as keyof typeof layers]} />{k.replace(/^./, (c) => c.toUpperCase())}</label>{/each}
        </div>
      {/if}
    </div>
  {/if}
  <div class="foot">
    <span>{cursor ? `${cursor.x}, ${cursor.y}` : '640 × 480'}</span>{#if cursor}<span>gray {cursor.v}</span>{/if}<span class="grow"></span>
    {#if o.outcome !== 'good'}<button class="link" onclick={() => view.show('surface')}>Show what decided</button>{/if}<span>{Math.round(at.k * 100)} %</span>
  </div>
</div>

<style>
  .view { position: relative; width: 100%; height: 100%; overflow: hidden; background: var(--app); cursor: default; outline-offset: -2px; touch-action: none; }
  .panning { cursor: grabbing; }
  .paper { position: absolute; left: 0; top: 0; transform-origin: 0 0; }
  canvas, svg { position: absolute; left: 0; top: 0; }
  svg { overflow: visible; }
  svg * { vector-effect: non-scaling-stroke; }
  .found { fill: none; stroke: oklch(0.78 0.13 200); stroke-width: 1.5; }
  .wrong { fill: none; stroke: oklch(0.68 0.2 25); stroke-width: 2; }
  .defect { fill: none; stroke: oklch(0.68 0.2 25); stroke-width: 1.5; }
  .label { fill: oklch(0.78 0.16 30); paint-order: stroke; stroke: oklch(0.15 0 0); vector-effect: none; }
  .zone { fill: transparent; stroke: oklch(0.8 0.11 250); stroke-width: 1.2; stroke-dasharray: 5 4; }
  .zone.edit { stroke-dasharray: none; cursor: move; fill: oklch(0.8 0.11 250 / 0.1); }
  .handle { fill: oklch(0.99 0 0); stroke: oklch(0.5 0.14 250); stroke-width: 1.2; }
  .handle:hover { fill: oklch(0.8 0.11 250); }
  .turn { cursor: grab; }
  .says { position: absolute; padding: 2px 7px; border-radius: var(--r-1); background: var(--text); color: var(--surface); font-size: var(--t-1); pointer-events: none; white-space: nowrap; }
  .bar { position: absolute; top: 8px; right: 8px; padding: 2px; display: flex; flex-direction: column; border-radius: var(--r-2); box-shadow: var(--shadow-1); }
  .layers { position: absolute; right: 36px; top: 54px; background: var(--raised); border: 1px solid var(--line); border-radius: var(--r-2); padding: 6px 10px; box-shadow: var(--shadow-2); display: grid; gap: 4px; }
  .foot { position: absolute; left: 0; right: 0; bottom: 0; display: flex; gap: 12px; padding: 3px 10px; font-size: var(--t-1); color: var(--text-2); background: color-mix(in oklch, var(--app) 82%, transparent); }
  .link { color: var(--accent); } .link:hover { text-decoration: underline; }
</style>
