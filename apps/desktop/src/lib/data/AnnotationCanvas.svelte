<script lang="ts">
  // A sample's picture with its annotations, and the tools that change
  // them. Positions are pixels of the original image, whatever the zoom
  // and the display's pixel ratio. One finished gesture is one change.
  import { untrack } from 'svelte';
  import type { DrawnAnnotation } from '$lib/bindings/data/DrawnAnnotation';
  import type { Overlay } from '$lib/bindings/Overlay';
  import type { ShownSample } from '$lib/backend/data';
  import { drawOverlay } from '$lib/viewer/draw';
  import { constrainHandle } from '$lib/viewer/constrain';
  import { Picture } from '$lib/viewer/picture.svelte';
  import { fit, zoomAt } from '$lib/viewer/transform';
  import type { AnnotateModel } from '$lib/state/annotate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import { annotationAt, shifted, snapped, within, type Point } from './hit';

  let {
    data,
    shown,
    annotate = null,
    extra = null,
    look,
    snap = false,
    testid = 'data-canvas',
    label = 'Picture',
  }: {
    data: DataModel;
    shown: ShownSample | null;
    /** The editor whose tools act here; without it the picture is only looked at. */
    annotate?: AnnotateModel | null;
    /** More annotations, drawn dashed: a suggestion. */
    extra?: ShownSample | null;
    /** Where the picture is on screen and what is visible; shared by linked pictures. */
    look: Pick<AnnotateModel, 'view' | 'opacity' | 'labels'>;
    snap?: boolean;
    testid?: string;
    label?: string;
  } = $props();

  /** How near an outline or handle a press must be, in screen pixels. */
  const REACH = 7;
  /** A press that moves less is a click. */
  const STILL = 3;

  let base = $state<HTMLCanvasElement | null>(null);
  let areas = $state<HTMLCanvasElement | null>(null);
  let top = $state<HTMLCanvasElement | null>(null);
  let size = $state({ width: 0, height: 0 });
  let pointer = $state<Point | null>(null);
  let space = $state(false);

  const api = untrack(() => data.api);
  const picture = new Picture(api);
  const covered = new Picture(api, true);
  const suggested = new Picture(api, true);
  const ratio = $derived(typeof window === 'undefined' ? 1 : window.devicePixelRatio || 1);
  const image = $derived(shown?.image ?? null);
  const view = $derived(look.view);

  type Gesture =
    | { kind: 'pan'; from: Point; moved: boolean }
    | { kind: 'frame'; from: Point; to: Point; add: boolean }
    | { kind: 'move'; from: Point; to: Point; moved: boolean }
    | { kind: 'handle'; id: string; handle: string; start: Point; to: Point; moved: boolean }
    | { kind: 'drag'; from: Point; to: Point; box: boolean }
    | { kind: 'stroke'; path: Point[]; erase: boolean };
  let gesture = $state.raw<Gesture | null>(null);
  /** Points clicked so far, of a type made of several. */
  let clicked = $state.raw<Point[]>([]);
  /** What the annotation looks like while one of its handles is dragged. */
  let preview = $state.raw<{ id: string; overlay: Overlay } | null>(null);

  const annotations = $derived((shown?.drawing.annotations ?? []).filter((a) => annotate?.visible(a) ?? true));
  const selected = $derived(new Set(annotate?.selected ?? []));
  const tool = $derived(annotate?.tool ?? 'select');
  const editable = $derived(annotate !== null && !annotate.locked);
  const typed = $derived(typeof tool === 'object' ? (annotate?.typesOf(annotate.definition).find((t) => t.id === tool.draw) ?? null) : null);
  const color = $derived.by(() => {
    const cls = annotate?.cls;
    return shown?.drawing.annotations.find((a) => a.class === cls)?.color ?? annotate?.definition?.color ?? '#facc15';
  });

  $effect(() => {
    const now = shown;
    untrack(() => {
      picture.show(now?.image ?? null);
      covered.show(now?.areas ?? null);
      // What a gesture showed is now what the service answered.
      preview = null;
    });
  });
  $effect(() => {
    const now = extra?.areas ?? null;
    untrack(() => suggested.show(now));
  });
  let framed = '';
  $effect(() => {
    const key = image ? `${image.width}x${image.height}` : '';
    if (key === framed || key === '' || size.width === 0) return;
    framed = key;
    untrack(reset);
  });
  // Another sample: what was begun on the last one is given up.
  $effect(() => {
    void annotate?.id;
    void tool;
    untrack(cancel);
  });
  $effect(() => {
    picture.want(view, size, ratio);
    covered.want(view, size, ratio);
    suggested.want(view, size, ratio);
  });

  export function reset(): void {
    if (image) look.view = fit(size, image);
  }
  export function actual(): void {
    look.view = zoomAt(view, size.width / 2, size.height / 2, 1 / ratio / view.scale);
  }
  function cancel(): boolean {
    const some = gesture !== null || clicked.length > 0;
    gesture = null;
    clicked = [];
    preview = null;
    return some;
  }

  const map = (x: number, y: number): Point => [x * view.scale + view.x, y * view.scale + view.y];
  const toImage = (p: Point): Point => [(p[0] - view.x) / view.scale, (p[1] - view.y) / view.scale];

  function sized(canvas: HTMLCanvasElement | null): CanvasRenderingContext2D | null {
    const context = canvas?.getContext('2d') ?? null;
    if (!canvas || !context) return null;
    const [w, h] = [Math.round(size.width * ratio), Math.round(size.height * ratio)];
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    return context;
  }
  $effect(() => {
    const context = sized(base);
    if (context) picture.paint(context, view, size, ratio);
  });
  $effect(() => {
    const context = sized(areas);
    if (context) covered.paint(context, view, size, ratio);
  });

  $effect(() => {
    const context = sized(top);
    if (!context) return;
    suggested.paint(context, view, size, ratio);
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    if (!image) return;
    const extent = Math.hypot(size.width, size.height);
    const g = gesture;
    for (const a of annotations) {
      if (!a.overlay) continue;
      const on = selected.has(a.id);
      let overlay = preview?.id === a.id ? preview.overlay : a.overlay;
      if (on && g?.kind === 'move' && g.moved) overlay = shifted(overlay, g.to[0] - g.from[0], g.to[1] - g.from[1]);
      const handles = on && selected.size === 1 && tool === 'select' && editable;
      drawOverlay(context, overlay, map, view.scale, extent, { color: a.color, width: on ? 2.5 : 1.5, opacity: 1, line: a.predicted ? 'dashed' : 'solid', labels: look.labels }, handles, annotate?.handle ?? null);
      if (look.labels) name(context, overlay, data.className(a.class), a.color);
    }
    for (const a of extra?.drawing.annotations ?? []) {
      if (a.overlay) drawOverlay(context, a.overlay, map, view.scale, extent, { color: a.color, width: 2, opacity: 1, line: 'dashed', labels: false }, false);
    }
    context.strokeStyle = color;
    context.fillStyle = color;
    context.lineWidth = 1.5;
    if (annotate) {
      for (const p of annotate.positive) dot(context, p, '#22c55e', '+');
      for (const p of annotate.negative) dot(context, p, '#ef4444', '−');
      if (annotate.corners) box(context, ...annotate.corners);
    }
    if (g?.kind === 'frame' || g?.kind === 'drag') {
      context.setLineDash(g.kind === 'frame' || g.box ? [4, 3] : []);
      const line = g.kind === 'drag' && typed !== null;
      if (line) {
        context.beginPath();
        context.moveTo(...map(...g.from));
        context.lineTo(...map(...g.to));
        context.stroke();
      }
      box(context, g.from, g.to);
      context.setLineDash([]);
    }
    if (clicked.length > 0) {
      context.beginPath();
      [...clicked, ...(pointer ? [placed(pointer)] : [])].forEach((p, i) => (i === 0 ? context.moveTo(...map(...p)) : context.lineTo(...map(...p))));
      context.stroke();
      for (const p of clicked) {
        const [x, y] = map(...p);
        context.fillRect(x - 3, y - 3, 6, 6);
      }
    }
    const brush = tool === 'brush' || tool === 'eraser';
    if (g?.kind === 'stroke') {
      context.save();
      context.globalAlpha = look.opacity;
      context.strokeStyle = g.erase ? '#ffffff' : color;
      context.lineWidth = 2 * annotate!.radius * view.scale;
      context.lineCap = 'round';
      context.lineJoin = 'round';
      context.beginPath();
      g.path.forEach((p, i) => (i === 0 ? context.moveTo(...map(...p)) : context.lineTo(...map(...p))));
      if (g.path.length === 1) context.lineTo(...map(...g.path[0]!));
      context.stroke();
      context.restore();
    }
    if (brush && pointer && annotate) {
      const [x, y] = map(...pointer);
      context.strokeStyle = tool === 'eraser' ? '#ffffff' : color;
      context.beginPath();
      context.arc(x, y, annotate.radius * view.scale, 0, 2 * Math.PI);
      context.stroke();
    }
  });

  function box(context: CanvasRenderingContext2D, a: Point, b: Point): void {
    const [p, q] = [map(...a), map(...b)];
    context.strokeRect(Math.min(p[0], q[0]), Math.min(p[1], q[1]), Math.abs(p[0] - q[0]), Math.abs(p[1] - q[1]));
  }
  function dot(context: CanvasRenderingContext2D, p: Point, fill: string, sign: string): void {
    const [x, y] = map(...p);
    context.save();
    context.fillStyle = fill;
    context.beginPath();
    context.arc(x, y, 6, 0, 2 * Math.PI);
    context.fill();
    context.fillStyle = '#fff';
    context.font = 'bold 11px sans-serif';
    context.textAlign = 'center';
    context.textBaseline = 'middle';
    context.fillText(sign, x, y);
    context.restore();
  }
  /** The class by the top of what is drawn. */
  function name(context: CanvasRenderingContext2D, overlay: Overlay, text: string, fill: string): void {
    let at: Point | null = null;
    for (const s of overlay.shapes) {
      const points: Point[] = s.kind === 'polyline' ? s.points : s.kind === 'circle' ? [[s.x, s.y - s.radius]] : [[s.x, s.y]];
      for (const p of points) if (!at || p[1] < at[1]) at = p;
    }
    if (!at) return;
    const [x, y] = map(...at);
    context.font = '11px sans-serif';
    const w = context.measureText(text).width;
    context.fillStyle = 'rgba(0,0,0,0.65)';
    context.fillRect(x, y - 17, w + 8, 14);
    context.fillStyle = fill;
    context.fillRect(x, y - 17, 3, 14);
    context.fillStyle = '#fff';
    context.fillText(text, x + 5, y - 6);
  }

  // Pointing ---------------------------------------------------------------

  const local = (e: PointerEvent | MouseEvent): Point => {
    const r = top!.getBoundingClientRect();
    return [e.clientX - r.left, e.clientY - r.top];
  };
  /** Where a point of a new or changed shape goes. */
  const placed = (p: Point, except: string | null = null): Point =>
    snap ? snapped(p, annotations.filter((a) => a.id !== except), REACH / view.scale, true) : p;

  function handleAt(p: Point): { id: string; handle: string; at: Point } | null {
    const only = annotate?.only;
    if (!only || !editable || only.locked) return null;
    const overlay = annotations.find((a) => a.id === only.id)?.overlay;
    let best: { id: string; handle: string; at: Point } | null = null;
    let near = REACH;
    for (const h of overlay?.handles ?? []) {
      const [x, y] = map(h.x, h.y);
      const d = Math.hypot(x - p[0], y - p[1]);
      // A vertex wins over the place to insert one beside it.
      if (d < near || (d === near && h.role !== 'insert')) [best, near] = [{ id: only.id, handle: h.id, at: [h.x, h.y] }, d];
    }
    return best;
  }

  function down(e: PointerEvent): void {
    if (!image) return;
    top?.focus();
    top?.setPointerCapture?.(e.pointerId);
    const p = local(e);
    const at = toImage(p);
    if (e.button === 1 || space || !annotate || (e.button === 0 && !editable && tool !== 'select')) {
      gesture = { kind: 'pan', from: p, moved: false };
      e.preventDefault();
      return;
    }
    if (tool === 'assist' && (e.button === 0 || e.button === 2)) {
      void annotate.prompt(e.button === 2 || e.altKey ? { negative: at } : { positive: at });
      return;
    }
    if (e.button !== 0) return;
    if (tool === 'select') {
      const handle = handleAt(p);
      if (handle) {
        annotate.handle = handle.handle;
        gesture = { kind: 'handle', id: handle.id, handle: handle.handle, start: handle.at, to: handle.at, moved: false };
        return;
      }
      const hit = annotationAt(annotations, at, REACH / view.scale);
      const more = e.shiftKey || e.ctrlKey || e.metaKey;
      if (hit === null) {
        if (more) gesture = { kind: 'frame', from: at, to: at, add: true };
        else gesture = { kind: 'pan', from: p, moved: false };
        return;
      }
      if (more) annotate.toggle(hit);
      else if (!selected.has(hit)) annotate.select([hit]);
      const held = annotate.selected.some((id) => annotate.annotations.get(id)?.locked);
      gesture = editable && !held && !more ? { kind: 'move', from: at, to: at, moved: false } : null;
      return;
    }
    if (tool === 'brush' || tool === 'eraser') gesture = { kind: 'stroke', path: [at], erase: tool === 'eraser' };
    else if (tool === 'fill') void annotate.change({ set: 'flood', at });
    else if (tool === 'assist-box') gesture = { kind: 'drag', from: at, to: at, box: true };
    else if (typed?.gesture.kind === 'drag') {
      const from = placed(at);
      gesture = { kind: 'drag', from, to: from, box: false };
    } else if (typed?.gesture.kind === 'click') void annotate.draw(typed.id, [placed(at)]);
    else if (typed?.gesture.kind === 'clicks') {
      const first = clicked[0];
      const least = typed.gesture.min;
      // A click on the first point closes what is closed.
      if (first && clicked.length >= Math.max(least, 3) && Math.hypot(...([0, 1].map((i) => map(...first)[i]! - p[i]!) as Point)) <= REACH) void finish();
      else if (e.detail < 2) {
        clicked = [...clicked, placed(at)];
        if (clicked.length === typed.gesture.max) void finish();
      }
    }
  }

  let asking = false;
  let next: Point | null = null;
  /** The shape as the dragged handle would make it, one question at a time. */
  async function ask(id: string, handle: string, to: Point): Promise<void> {
    next = to;
    const geometry = annotate?.annotations.get(id)?.geometry;
    if (asking || !geometry) return;
    asking = true;
    try {
      while (next !== null) {
        const at: Point = next;
        next = null;
        const backend = data.app.backend;
        const literal = await backend.moveHandle(geometry.type, geometry.value, handle, at[0], at[1]);
        const [overlay] = await backend.literalOverlays(geometry.type, literal);
        if (overlay && gesture?.kind === 'handle' && gesture.id === id) preview = { id, overlay };
      }
    } catch {
      // Not a possible shape there; the last one stays on screen.
    } finally {
      asking = false;
    }
  }

  function move(e: PointerEvent): void {
    if (!image) return;
    const p = local(e);
    const at = toImage(p);
    pointer = at;
    const g = gesture;
    if (!g) return;
    const apart = (from: Point) => Math.hypot(...([0, 1].map((i) => map(...from)[i]! - p[i]!) as Point)) >= STILL;
    if (g.kind === 'pan') {
      if (!g.moved && Math.hypot(p[0] - g.from[0], p[1] - g.from[1]) < STILL) return;
      look.view = { ...view, x: view.x + p[0] - g.from[0], y: view.y + p[1] - g.from[1] };
      gesture = { ...g, from: p, moved: true };
    } else if (g.kind === 'stroke') {
      const last = g.path[g.path.length - 1]!;
      // Closer points than half a pixel say nothing new.
      if (Math.hypot(at[0] - last[0], at[1] - last[1]) * Math.max(1, view.scale) >= 0.5) gesture = { ...g, path: [...g.path, at] };
    } else if (g.kind === 'handle') {
      const role = annotations.find((a) => a.id === g.id)?.overlay?.handles?.find((h) => h.id === g.handle)?.role;
      const anchor = annotations.find((a) => a.id === g.id)?.overlay?.handles?.find((h) => h.role === 'move');
      const to = e.shiftKey ? constrainHandle(role, g.start, anchor ? [anchor.x, anchor.y] : null, at) : placed(at, g.id);
      const moved = g.moved || apart(g.start);
      gesture = { ...g, to, moved };
      if (moved) void ask(g.id, g.handle, to);
    } else if (g.kind === 'move') {
      const to: Point = snap ? [g.from[0] + Math.round(at[0] - g.from[0]), g.from[1] + Math.round(at[1] - g.from[1])] : at;
      gesture = { ...g, to, moved: g.moved || apart(g.from) };
    } else gesture = { ...g, to: g.kind === 'drag' && !g.box ? placed(at) : at };
  }

  async function up(): Promise<void> {
    const g = gesture;
    if (!g || !annotate) {
      gesture = null;
      return;
    }
    if (g.kind === 'pan') {
      gesture = null;
      if (!g.moved && tool === 'select') annotate.select([]);
      return;
    }
    if (g.kind === 'frame') {
      const inside = annotations.filter((a) => a.overlay && within(a.overlay, g.from, g.to)).map((a) => a.id);
      annotate.select([...new Set([...annotate.selected, ...inside])]);
      gesture = null;
      return;
    }
    // Shown until the service has answered, so that nothing jumps back.
    if (g.kind === 'move' && g.moved) await annotate.translate(g.to[0] - g.from[0], g.to[1] - g.from[1]);
    else if (g.kind === 'handle' && g.moved) await annotate.change({ set: 'handle', handle: g.handle, to: g.to });
    else if (g.kind === 'stroke') await annotate.stroke(g.path, g.erase);
    else if (g.kind === 'drag' && (g.from[0] !== g.to[0] || g.from[1] !== g.to[1])) {
      if (g.box) void annotate.prompt({ corners: [g.from, g.to] });
      else if (typed) await annotate.draw(typed.id, [g.from, g.to]);
    }
    if (gesture === g) gesture = null;
    preview = null;
  }

  /** Ends a shape made of several clicks. */
  async function finish(): Promise<void> {
    if (!annotate || typed?.gesture.kind !== 'clicks' || clicked.length < typed.gesture.min) return;
    const points = clicked;
    clicked = [];
    await annotate.draw(typed.id, points);
  }

  function wheel(e: WheelEvent): void {
    if (!image) return;
    e.preventDefault();
    if ((e.ctrlKey || e.metaKey) && annotate && (tool === 'brush' || tool === 'eraser')) {
      annotate.radius = Math.min(500, Math.max(0.5, annotate.radius * Math.exp(-e.deltaY / 400)));
      return;
    }
    const [x, y] = local(e);
    look.view = zoomAt(view, x, y, Math.exp(-e.deltaY / 500));
  }

  const ARROWS: Record<string, Point> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  function key(e: KeyboardEvent): void {
    const k = e.key.toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    if (k === ' ') space = true;
    else if (k === '0') reset();
    else if (k === '1' && !ctrl) actual();
    else if (k === '+' || k === '=') look.view = zoomAt(view, size.width / 2, size.height / 2, 1.25);
    else if (k === '-') look.view = zoomAt(view, size.width / 2, size.height / 2, 0.8);
    else if (!annotate) return;
    else if (k === 'escape') {
      if (!cancel()) {
        if (annotate.suggestion || annotate.positive.length > 0 || annotate.negative.length > 0) annotate.forgetPrompts();
        else if (annotate.selected.length > 0) annotate.select([]);
        else annotate.tool = 'select';
      }
    } else if (k === 'enter') {
      if (annotate.suggestion) void annotate.accept();
      else void finish();
    } else if (k === 'n' || k === 'pagedown') void annotate.step(1);
    else if (k === 'p' || k === 'pageup') void annotate.step(-1);
    else if (ctrl && k === 'a') annotate.selectAll();
    else if (ctrl && k === 'c') annotate.copy();
    else if (k === 'v' && !ctrl) annotate.tool = 'select';
    else if (!editable) return;
    else if (k === 'backspace' && clicked.length > 0) clicked = clicked.slice(0, -1);
    else if (k === 'delete' || k === 'backspace') void annotate.remove();
    else if (ctrl && k === 'v') void annotate.paste();
    else if (ctrl && k === 'd') void annotate.duplicate();
    else if (!ctrl && k === 'b') annotate.tool = 'brush';
    else if (!ctrl && k === 'e') annotate.tool = 'eraser';
    else if (k === '[') annotate.radius = Math.max(0.5, annotate.radius / 1.25);
    else if (k === ']') annotate.radius = Math.min(500, annotate.radius * 1.25);
    else if (ARROWS[e.key] && annotate.selected.length > 0) {
      const [dx, dy] = ARROWS[e.key]!;
      const step = e.shiftKey ? 10 : 1;
      const overlay = annotations.find((a) => a.id === annotate.only?.id)?.overlay;
      const handle = overlay?.handles?.find((h) => h.id === annotate.handle);
      if (handle) void annotate.change({ set: 'handle', handle: handle.id, to: [handle.x + dx * step, handle.y + dy * step] });
      else void annotate.translate(dx * step, dy * step);
    } else return;
    e.preventDefault();
    e.stopPropagation();
  }
</script>

<div class="relative size-full bg-neutral-900" bind:clientWidth={size.width} bind:clientHeight={size.height}>
  <canvas bind:this={base} class="absolute inset-0 size-full"></canvas>
  <canvas bind:this={areas} class="absolute inset-0 size-full" style:opacity={look.opacity}></canvas>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <canvas
    bind:this={top}
    class="absolute inset-0 size-full touch-none outline-none focus-visible:ring-1 focus-visible:ring-ring"
    class:cursor-crosshair={tool !== 'select' && !space}
    class:cursor-grab={space}
    tabindex="0"
    aria-label="{label}. Wheel zooms, dragging beside annotations moves, 0 fits."
    data-testid={testid}
    data-scale={view.scale}
    data-x={view.x}
    data-y={view.y}
    data-ready={picture.ready}
    data-clicked={clicked.length}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={() => void up()}
    onpointercancel={cancel}
    onpointerleave={() => (pointer = null)}
    ondblclick={() => void finish()}
    oncontextmenu={(e) => e.preventDefault()}
    onwheel={wheel}
    onkeydown={key}
    onkeyup={(e) => e.key === ' ' && (space = false)}
    onblur={() => (space = false)}
  ></canvas>
  {#if pointer && image}
    <span class="pointer-events-none absolute right-1 bottom-1 bg-black/60 px-1 font-mono text-[11px] text-white">{pointer[0].toFixed(1)}, {pointer[1].toFixed(1)} · {Math.round(view.scale * ratio * 100)} %</span>
  {/if}
</div>
