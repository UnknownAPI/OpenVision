<script lang="ts">
  // The picture of a view with what was found, expected and left out drawn
  // over it. Pixels come as an overview and tiles (`viewer/raster.ts`),
  // overlays from the backend; positions are pixels of the original image.
  import type { Preview } from '$lib/backend/preview';
  import { TOOL_POINTS, type Point, type StudioModel } from '$lib/state/studio.svelte';
  import { drawOverlay } from '$lib/viewer/draw';
  import { levelFor, makeTile, OVERVIEW_DIMENSION, paintTile, TileCache, tileKey, tilesCovering, visibleSource } from '$lib/viewer/raster';
  import { fit, zoomAt, type ViewTransform } from '$lib/viewer/transform';

  let { studio, api }: { studio: StudioModel; api: import('$lib/backend/studio').StudioApi } = $props();

  // Okabe–Ito: told apart with the common colour-vision deficiencies.
  const COLORS: Record<string, string> = {
    features: '#56B4E9',
    expected: '#F0E442',
    residuals: '#D55E00',
    axes: '#009E73',
    grid: '#E69F00',
    distortion: '#CC79A7',
    coverage: '#0072B2',
  };
  const MARK = '#facc15';
  const MEASURE = '#e879f9';
  /** How near a feature a press must be, in screen pixels. */
  const REACH = 10;

  let canvas = $state<HTMLCanvasElement | null>(null);
  let size = $state({ width: 0, height: 0 });
  let view = $state<ViewTransform>({ scale: 1, x: 0, y: 0 });
  let overview = $state.raw<{ handle: number; surface: HTMLCanvasElement | null } | null>(null);
  let tiles = $state(0);
  let drag: { x: number; y: number; moved: boolean; feature: number | null } | null = null;
  let moving = $state<Point | null>(null);

  const cache = new TileCache(64 * 1024 * 1024);
  const pending = new Set<string>();
  const info = $derived(studio.shown?.info ?? null);
  const source = $derived(info ? { width: info.width, height: info.height } : null);
  const ratio = $derived(typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1);

  function surfaceOf(p: Preview): HTMLCanvasElement | null {
    const c = document.createElement('canvas');
    c.width = p.width;
    c.height = p.height;
    const context = c.getContext('2d');
    if (!context) return null;
    const data = context.createImageData(p.width, p.height);
    data.data.set(p.pixels);
    context.putImageData(data, 0, 0);
    return c;
  }

  /** The view stays when another picture of the same size is shown. */
  let shownSize = '';
  $effect(() => {
    const now = info;
    if (!now) {
      overview = null;
      return;
    }
    cache.retain(new Set([now.handle]));
    api.fetchPreview(now.handle, OVERVIEW_DIMENSION).then(
      (p) => {
        if (studio.shown?.info.handle === now.handle) overview = { handle: now.handle, surface: surfaceOf(p) };
      },
      () => {},
    );
  });
  $effect(() => {
    const key = info ? `${info.width}x${info.height}` : '';
    if (key === shownSize || size.width === 0) return;
    shownSize = key;
    reset();
  });

  export function reset(): void {
    if (info) view = fit(size, { width: info.width, height: info.height });
  }

  // Tiles of the detail the overview does not have.
  $effect(() => {
    const [now, s] = [info, source];
    if (!now || !s) return;
    const level = levelFor(view.scale * ratio);
    if (2 ** level >= Math.max(s.width, s.height) / OVERVIEW_DIMENSION) return;
    const rect = visibleSource(view, size, s);
    if (!rect) return;
    for (const region of tilesCovering(level, rect, s)) {
      const key = tileKey(now.handle, region);
      if (pending.has(key) || cache.get(key)) continue;
      pending.add(key);
      api
        .fetchRegion(now.handle, region)
        .then((r) => {
          cache.put(key, makeTile(now.handle, r));
          tiles += 1;
        })
        .catch(() => {})
        .finally(() => pending.delete(key));
    }
  });

  const map = (x: number, y: number): Point => [x * view.scale + view.x, y * view.scale + view.y];
  const toImage = (p: Point): Point => [(p[0] - view.x) / view.scale, (p[1] - view.y) / view.scale];

  $effect(() => {
    const context = canvas?.getContext('2d');
    if (!canvas || !context) return;
    canvas.width = Math.round(size.width * ratio);
    canvas.height = Math.round(size.height * ratio);
    void tiles;
    context.clearRect(0, 0, canvas.width, canvas.height);
    if (!info || !source) return;
    context.setTransform(view.scale * ratio, 0, 0, view.scale * ratio, view.x * ratio, view.y * ratio);
    context.imageSmoothingEnabled = view.scale * ratio < 1;
    if (overview?.handle === info.handle && overview.surface) context.drawImage(overview.surface, 0, 0, source.width, source.height);
    const rect = visibleSource(view, size, source);
    if (rect) {
      for (const region of tilesCovering(levelFor(view.scale * ratio), rect, source)) {
        const tile = cache.peek(tileKey(info.handle, region));
        if (tile) paintTile(context, tile);
      }
    }
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    const extent = Math.hypot(size.width, size.height);
    for (const layer of studio.shown?.layers ?? []) {
      if (studio.hiddenLayers.has(layer.id)) continue;
      const style = { color: COLORS[layer.id] ?? MARK, width: 1.25, opacity: 1 };
      for (const overlay of layer.overlays) drawOverlay(context, overlay, map, view.scale, extent, style, false);
    }
    if (studio.correction !== null) return;
    const state = studio.current;
    // What was left out, crossed; what is selected, ringed with its number.
    state?.features.forEach((id, i) => {
      const at = state.positions[i]!;
      const [x, y] = map(...(id === studio.feature && moving ? moving : at));
      context.lineWidth = 1.5;
      if (state.excluded.includes(id) || !state.included) {
        context.strokeStyle = COLORS.residuals!;
        context.beginPath();
        context.moveTo(x - 5, y - 5);
        context.lineTo(x + 5, y + 5);
        context.moveTo(x + 5, y - 5);
        context.lineTo(x - 5, y + 5);
        context.stroke();
      }
      if (id === studio.feature) {
        context.strokeStyle = MARK;
        context.beginPath();
        context.arc(x, y, 9, 0, 2 * Math.PI);
        context.stroke();
        label(context, `${id}`, x, y);
      }
    });
    const drawn = studio.tried.filter((t) => t.view === studio.selected).map((t) => ({ points: t.points, tool: t.tool, text: `#${t.id}` }));
    if (studio.tool !== 'select' && studio.tool !== 'place') drawn.push({ points: studio.points, tool: studio.tool, text: '' });
    for (const { points, tool, text } of drawn) {
      context.strokeStyle = MEASURE;
      context.fillStyle = MEASURE;
      context.lineWidth = 1.5;
      const at = points.map((p) => map(...p));
      context.beginPath();
      // Pairs for edges and lines, a path or polygon for the rest.
      const pairs = tool === 'width' || tool === 'angle' ? [[0, 1], [2, 3]] : tool === 'point_line' ? [[1, 2]] : null;
      if (pairs) {
        for (const [a, b] of pairs) {
          if (!at[a!] || !at[b!]) continue;
          context.moveTo(...at[a!]!);
          context.lineTo(...at[b!]!);
        }
      } else if (tool !== 'circle') {
        at.forEach((p, i) => (i === 0 ? context.moveTo(...p) : context.lineTo(...p)));
        if (tool === 'area') context.closePath();
      }
      context.stroke();
      for (const [x, y] of at) context.fillRect(x - 2.5, y - 2.5, 5, 5);
      if (text && at[0]) label(context, text, at[0][0], at[0][1]);
    }
  });

  function label(context: CanvasRenderingContext2D, text: string, x: number, y: number): void {
    context.font = '11px sans-serif';
    const w = context.measureText(text).width;
    context.fillStyle = 'rgba(0,0,0,0.65)';
    context.fillRect(x + 8, y - 18, w + 6, 14);
    context.fillStyle = '#fff';
    context.fillText(text, x + 11, y - 7);
  }

  const local = (e: PointerEvent | MouseEvent): Point => {
    const r = canvas!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  const selectedAt = (p: Point): number | null => {
    const s = studio.current;
    if (studio.tool !== 'select' || studio.feature === null || !s || studio.correction !== null) return null;
    const at = s.positions[s.features.indexOf(studio.feature)];
    if (!at) return null;
    const [x, y] = map(...at);
    return Math.hypot(x - p[0], y - p[1]) <= REACH ? studio.feature : null;
  };

  function down(e: PointerEvent): void {
    if (!info || e.button !== 0) return;
    canvas?.focus();
    canvas?.setPointerCapture?.(e.pointerId);
    const p = local(e);
    drag = { x: p[0], y: p[1], moved: false, feature: selectedAt(p) };
  }
  function move(e: PointerEvent): void {
    if (!info || !source) return;
    const p = local(e);
    const at = toImage(p);
    const inside = at[0] >= 0 && at[1] >= 0 && at[0] <= source.width && at[1] <= source.height;
    void studio.point(inside ? at : null);
    if (!drag) return;
    const [dx, dy] = [p[0] - drag.x, p[1] - drag.y];
    if (!drag.moved && Math.hypot(dx, dy) < 4) return;
    drag.moved = true;
    // The selected feature is moved by dragging it, the picture otherwise.
    if (drag.feature !== null) moving = at;
    else {
      view = { ...view, x: view.x + dx, y: view.y + dy };
      [drag.x, drag.y] = p;
    }
  }
  async function up(e: PointerEvent): Promise<void> {
    const d = drag;
    drag = null;
    if (!d) return;
    const at = toImage(local(e));
    if (d.moved) {
      if (d.feature !== null && studio.current) {
        await studio.edit({ type: 'place_feature', view: studio.current.name, feature: d.feature, at, reason: 'moved by hand' });
      }
      moving = null;
      return;
    }
    await studio.press(at, REACH / view.scale);
  }
  function wheel(e: WheelEvent): void {
    e.preventDefault();
    const [x, y] = local(e);
    view = zoomAt(view, x, y, Math.exp(-e.deltaY * 0.0015));
  }
  function key(e: KeyboardEvent): void {
    if (e.key === 'Enter') void studio.finish();
    else if (e.key === 'Escape') {
      studio.points = [];
      studio.feature = null;
    } else if (e.key === '0') reset();
    else return;
    e.preventDefault();
  }

  const hint = $derived.by(() => {
    if (studio.correction !== null) return 'Measure and correct on the original picture.';
    if (studio.tool === 'select') return 'Click a feature to select it; drag the selected one to correct it.';
    if (studio.tool === 'place') return `Click where feature ${studio.placing} is.`;
    return `${TOOL_POINTS[studio.tool].name}: ${TOOL_POINTS[studio.tool].hint}.`;
  });
</script>

<div class="flex h-full min-h-0 flex-col">
  <div class="relative min-h-0 flex-1 bg-neutral-900" bind:clientWidth={size.width} bind:clientHeight={size.height}>
    <canvas
      bind:this={canvas}
      class="absolute inset-0 size-full touch-none outline-none focus-visible:ring-1 focus-visible:ring-ring"
      class:cursor-crosshair={studio.tool !== 'select'}
      tabindex="0"
      aria-label={info ? `Picture ${studio.selected}. ${hint} Wheel zooms, drag moves, 0 fits.` : 'No picture'}
      data-testid="studio-canvas"
      data-scale={view.scale}
      data-x={view.x}
      data-y={view.y}
      data-ready={overview !== null && overview.handle === info?.handle}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointerleave={() => void studio.point(null)}
      ondblclick={() => void studio.finish()}
      onwheel={wheel}
      onkeydown={key}
    ></canvas>
    {#if !info}
      <div class="absolute inset-0 flex items-center justify-center text-xs text-neutral-400">
        {studio.view?.target ? 'Add pictures of the target.' : 'Describe the target first, then add pictures of it.'}
      </div>
    {/if}
  </div>
  <div class="flex shrink-0 items-center gap-3 border-t bg-panel px-2 py-1 text-[11px]">
    <span class="truncate text-muted-foreground">{hint}</span>
    {#if studio.readout}
      <span class="ml-auto shrink-0 font-mono" class:text-muted-foreground={!studio.readout.ok} data-testid="studio-readout">{studio.readout.text}</span>
    {/if}
  </div>
</div>
