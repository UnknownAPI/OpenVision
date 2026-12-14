<script lang="ts" module>
  // Okabe–Ito: told apart with the common colour-vision deficiencies.
  export const LAYER_COLOURS: Record<string, string> = {
    features: '#56B4E9',
    expected: '#F0E442',
    residuals: '#D55E00',
    axes: '#009E73',
    grid: '#E69F00',
    distortion: '#CC79A7',
    coverage: '#0072B2',
  };
  export const MARK = '#facc15';
</script>

<script lang="ts">
  // The picture of a view with what was found, expected and left out drawn
  // over it. Pixels come as an overview and tiles (`viewer/raster.ts`),
  // overlays from the backend; positions are pixels of the original image.
  import Maximize from '@lucide/svelte/icons/maximize';
  import Minus from '@lucide/svelte/icons/minus';
  import Plus from '@lucide/svelte/icons/plus';
  import { untrack } from 'svelte';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import { TOOL_POINTS, type Point, type StudioModel } from '$lib/state/studio.svelte';
  import { drawOverlay } from '$lib/viewer/draw';
  import { Picture } from '$lib/viewer/picture.svelte';
  import { fit, wheelFactor, zoomAt, type ViewTransform } from '$lib/viewer/transform';

  let { studio, api }: { studio: StudioModel; api: import('$lib/backend/studio').StudioApi } = $props();

  const MEASURE = '#e879f9';
  /** How near a feature a press must be, in screen pixels. */
  const REACH = 10;

  let canvas = $state<HTMLCanvasElement | null>(null);
  let size = $state({ width: 0, height: 0 });
  let view = $state<ViewTransform>({ scale: 1, x: 0, y: 0 });
  let drag: { x: number; y: number; moved: boolean; feature: number | null } | null = null;
  let moving = $state<Point | null>(null);

  // The studio's backend does not change while its viewer lives.
  const picture = new Picture(untrack(() => api));
  const info = $derived(studio.shown?.info ?? null);
  const source = $derived(info ? { width: info.width, height: info.height } : null);
  const ratio = $derived(devicePixelRatio.current || 1);

  /** The view stays when another picture of the same size is shown. */
  let shownSize = '';
  $effect(() => {
    const now = info;
    untrack(() => picture.show(now));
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
  $effect(() => picture.want(view, size, ratio));

  const map = (x: number, y: number): Point => [x * view.scale + view.x, y * view.scale + view.y];
  const toImage = (p: Point): Point => [(p[0] - view.x) / view.scale, (p[1] - view.y) / view.scale];

  $effect(() => {
    const context = canvas?.getContext('2d');
    if (!canvas || !context) return;
    canvas.width = Math.round(size.width * ratio);
    canvas.height = Math.round(size.height * ratio);
    picture.paint(context, view, size, ratio);
    if (!info || !source) return;
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    const extent = Math.hypot(size.width, size.height);
    for (const layer of studio.shown?.layers ?? []) {
      if (studio.hiddenLayers.has(layer.id)) continue;
      const style = { color: LAYER_COLOURS[layer.id] ?? MARK, width: 1.25, opacity: 1 };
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
        context.strokeStyle = LAYER_COLOURS.residuals!;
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
    view = zoomAt(view, x, y, wheelFactor(e));
  }
  /** From the middle of what is seen. */
  function zoom(by: number): void {
    view = zoomAt(view, size.width / 2, size.height / 2, by);
  }
  /** The chosen feature takes part no more; the same key again brings it back. */
  function leaveOut(): void {
    const state = studio.current;
    const id = studio.feature;
    if (!state || id === null || studio.correction !== null) return;
    void studio.edit(state.excluded.includes(id) ? { type: 'include_features', view: state.name, features: [id] } : { type: 'exclude_features', view: state.name, features: [id], reason: '' });
  }
  function key(e: KeyboardEvent): void {
    if (e.key === 'Enter') void studio.finish();
    else if (e.key === 'Escape') {
      // One thing at a time: what is being dragged, the points, the choice, the tool.
      if (drag?.moved) [drag, moving] = [null, null];
      else if (studio.points.length > 0) studio.points = [];
      else if (studio.feature !== null) studio.feature = null;
      else studio.setTool('select');
    } else if (e.key === 'Delete' || e.key === 'Backspace') {
      if (studio.points.length > 0) studio.points = studio.points.slice(0, -1);
      else leaveOut();
    } else if (e.key === '+' || e.key === '=') zoom(1.25);
    else if (e.key === '-') zoom(0.8);
    else if (e.key === '0') reset();
    else return;
    e.preventDefault();
  }

  const hint = $derived.by(() => {
    if (studio.correction !== null) return 'Measure and correct on the original picture.';
    if (studio.tool === 'select') return studio.feature === null ? 'Click a feature to select it.' : 'Drag it to correct it; Delete leaves it out or takes it back.';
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
      data-ready={picture.ready}
      onpointerdown={down}
      onpointermove={move}
      onpointerup={up}
      onpointerleave={() => void studio.point(null)}
      ondblclick={() => void studio.finish()}
      onwheel={wheel}
      onkeydown={key}
    ></canvas>
    {#if info}
      <div class="ov-float absolute right-2 bottom-2 flex items-center p-0.5" role="toolbar" aria-label="Zoom">
        <button class="rounded-md p-1.5 hover:bg-accent" aria-label="Smaller" title="Smaller (-)" onclick={() => zoom(0.8)}><Minus class="size-3.5" /></button>
        <span class="w-11 text-center tabular-nums">{Math.round(view.scale * 100)}%</span>
        <button class="rounded-md p-1.5 hover:bg-accent" aria-label="Larger" title="Larger (+)" onclick={() => zoom(1.25)}><Plus class="size-3.5" /></button>
        <button class="rounded-md p-1.5 hover:bg-accent" aria-label="Show all of it" title="Show all of it (0)" onclick={reset}><Maximize class="size-3.5" /></button>
      </div>
    {/if}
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
