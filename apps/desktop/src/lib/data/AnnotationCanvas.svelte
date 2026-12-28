<script lang="ts">
  // A sample's picture with its annotations, and the tools that change
  // them. Positions are pixels of the original image, whatever the zoom
  // and the display's pixel ratio. One finished gesture is one change.
  import { untrack } from 'svelte';
  import { devicePixelRatio } from 'svelte/reactivity/window';
  import type { DrawnAnnotation } from '$lib/bindings/data/DrawnAnnotation';
  import type { Overlay } from '$lib/bindings/Overlay';
  import type { ShownSample } from '$lib/backend/data';
  import { drawOverlay } from '$lib/viewer/draw';
  import { constrainDrawing, constrainHandle, nudge } from '$lib/viewer/constrain';
  import { cursorOf, dimensions } from '$lib/viewer/live';
  import { Picture } from '$lib/viewer/picture.svelte';
  import { fit, pinched, turned, wheelFactor, ZOOM_STEP, zoomAt } from '$lib/viewer/transform';
  import type { AnnotateModel, Stroke } from '$lib/state/annotate.svelte';
  import type { DataModel } from '$lib/state/data.svelte';
  import { annotationAt, shifted, snapped, within, type Point } from './hit';
  import { crosses, tangled } from '$lib/viewer/outline';

  let {
    data,
    shown,
    annotate = null,
    extra = null,
    look,
    snap = false,
    foot = 0,
    sizing = false,
    onclass,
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
    /** Pixels at the bottom of the pane that tools lie over. */
    foot?: number;
    /** The size of the brush is being changed: it is shown in the middle. */
    sizing?: boolean;
    /** A digit chose the nth class. */
    onclass?: (nth: number) => void;
    testid?: string;
    label?: string;
  } = $props();

  /** How near an outline or handle a press must be, in screen pixels. */
  const REACH = 7;
  /** The same for a handle, which is small. */
  const GRIP = 10;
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
  const ratio = $derived(devicePixelRatio.current || 1);
  const image = $derived(shown?.image ?? null);
  const view = $derived(look.view);

  type Gesture =
    | { kind: 'pan'; from: Point; moved: boolean }
    | { kind: 'frame'; from: Point; to: Point; add: boolean }
    | { kind: 'move'; from: Point; to: Point; moved: boolean; keys?: boolean }
    | { kind: 'handle'; id: string; handle: string; start: Point; offset: Point; to: Point; moved: boolean; keys?: boolean }
    | { kind: 'drag'; from: Point; to: Point; box: boolean }
    | { kind: 'stroke'; path: Point[]; erase: boolean };
  let gesture = $state.raw<Gesture | null>(null);
  /** The button is down: until it is let go of, keys do not change anything else. */
  let pressed = false;
  /** Shift: straight, or in steps. */
  let shift = $state(false);
  /** Why what was clicked did not happen; gone with the next press. */
  let refused = $state.raw<string | null>(null);
  let telling: ReturnType<typeof setTimeout> | undefined;
  function refuse(why: string): void {
    refused = why;
    clearTimeout(telling);
    telling = setTimeout(() => (refused = null), 1800);
  }
  /** Whether what is clicked has an inside, as the type answered; `null`: not known yet. */
  let shut = $state<boolean | null>(null);
  /** Points clicked so far, of a type made of several. */
  let clicked = $state.raw<Point[]>([]);
  /** What the annotation looks like while one of its handles is dragged. */
  let preview = $state.raw<{ id: string; overlay: Overlay } | null>(null);
  /** The new shape as the backend makes it of the drag so far. */
  let making = $state.raw<Overlay | null>(null);
  /** What a press here would take. */
  let near = $state.raw<{ id: string; handle: string | null } | null>(null);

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
    if (image) look.view = fit(size, image, 8, foot);
  }
  export function zoom(steps: 1 | -1): void {
    look.view = zoomAt(view, size.width / 2, size.height / 2, ZOOM_STEP ** steps);
  }
  export function actual(): void {
    look.view = zoomAt(view, size.width / 2, size.height / 2, 1 / ratio / view.scale);
  }
  function cancel(): boolean {
    const some = gesture !== null || clicked.length > 0;
    gesture = null;
    clicked = [];
    preview = null;
    making = null;
    refused = null;
    pressed = false;
    clearTimeout(resting);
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
    // An answer to earlier prompts, while newer ones are answered: faint, so that it is not taken for theirs.
    const stale = !!annotate && annotate.suggestion !== null && !annotate.fresh;
    context.save();
    if (stale) context.globalAlpha = 0.35;
    suggested.paint(context, view, size, ratio);
    context.restore();
    context.setTransform(ratio, 0, 0, ratio, 0, 0);
    if (!image) return;
    const extent = Math.hypot(size.width, size.height);
    const g = gesture;
    for (const a of annotations) {
      if (!a.overlay) continue;
      const on = selected.has(a.id);
      const under = near?.id === a.id;
      let overlay = preview?.id === a.id ? preview.overlay : a.overlay;
      if (on && g?.kind === 'move' && g.moved) overlay = shifted(overlay, g.to[0] - g.from[0], g.to[1] - g.from[1]);
      const handles = on && selected.size === 1 && tool === 'select' && editable;
      drawOverlay(context, overlay, map, view.scale, extent, { color: a.color, width: on ? 2.5 : under ? 2 : 1.5, opacity: 1, line: a.predicted ? 'dashed' : 'solid', labels: look.labels }, handles, annotate?.handle ?? null, under ? (near?.handle ?? undefined) : undefined);
      if (look.labels) name(context, overlay, data.className(a.class), a.color);
    }
    for (const a of extra?.drawing.annotations ?? []) {
      if (a.overlay) drawOverlay(context, a.overlay, map, view.scale, extent, { color: a.color, width: 2, opacity: stale ? 0.35 : 1, line: 'dashed', labels: false }, false);
    }
    context.strokeStyle = color;
    context.fillStyle = color;
    context.lineWidth = 1.5;
    if (annotate) {
      for (const p of annotate.positive) dot(context, p, '#22c55e', '+');
      for (const p of annotate.negative) dot(context, p, '#ef4444', '−');
      if (annotate.corners) box(context, ...annotate.corners);
      // Given and not answered yet: a dashed ring, at once, before the model has said anything.
      if (annotate.assisting) {
        const { positive, negative, corners } = annotate.waiting;
        for (const p of [...positive, ...negative]) pending(context, p);
        if (corners) pending(context, [(corners[0][0] + corners[1][0]) / 2, (corners[0][1] + corners[1][1]) / 2]);
      }
    }
    if (g?.kind === 'frame' || g?.kind === 'drag') {
      context.setLineDash(g.kind === 'frame' || g.box ? [4, 3] : []);
      // Until the first answer, the place it is drawn in.
      if (g.kind === 'drag' && !g.box && making) drawOverlay(context, making, map, view.scale, extent, { color, width: 2, opacity: 1, line: 'solid', labels: false }, false);
      else box(context, g.from, g.to);
      context.setLineDash([]);
    }
    if (clicked.length > 0) {
      const end = closing ? clicked[0]! : pointer ? aimed(pointer) : null;
      const path = (points: readonly Point[]) => {
        context.beginPath();
        points.forEach((p, i) => (i === 0 ? context.moveTo(...map(...p)) : context.lineTo(...map(...p))));
      };
      if (closes) {
        context.save();
        context.globalAlpha = closing ? 0.25 : 0.1;
        path(end ? [...clicked, end] : clicked);
        context.fill();
        context.restore();
      }
      path(clicked);
      context.stroke();
      if (end) {
        context.save();
        if (crossing) context.strokeStyle = '#ef4444';
        if (!closing) context.setLineDash([5, 4]);
        path([clicked[clicked.length - 1]!, end]);
        context.stroke();
        context.restore();
      }
      for (const p of clicked.slice(closes ? 1 : 0)) {
        const [x, y] = map(...p);
        context.fillRect(x - 3, y - 3, 6, 6);
      }
      if (closes) {
        // The first point is where it ends.
        const [x, y] = map(...clicked[0]!);
        context.beginPath();
        context.arc(x, y, closing ? 7 : 4.5, 0, 2 * Math.PI);
        context.fillStyle = closing ? color : 'rgba(0,0,0,0.6)';
        context.fill();
        context.stroke();
      }
    }
    const brush = tool === 'brush' || tool === 'eraser';
    for (const s of annotate?.strokes ?? []) if (s.sample === annotate!.id) paint(context, s);
    if (g?.kind === 'stroke') paint(context, { path: g.path, erase: g.erase, color, radius: annotate!.radius });
    if (brush && annotate && (sizing || pointer)) {
      const [x, y] = sizing || !pointer ? [size.width / 2, size.height / 2] : map(...pointer);
      // A dark line under the coloured one: seen on light and on dark.
      const lines: [number, string][] = [[3.5, 'rgba(0,0,0,0.5)'], [1.5, tool === 'eraser' ? '#ffffff' : color]];
      for (const [width, stroke] of lines) {
        context.lineWidth = width;
        context.strokeStyle = stroke;
        context.beginPath();
        context.arc(x, y, annotate.radius * view.scale, 0, 2 * Math.PI);
        context.stroke();
      }
    }
  });

  /** A stroke as the brush makes it: round, and as wide as the circle that is shown. */
  function paint(context: CanvasRenderingContext2D, s: Omit<Stroke, 'sample'>): void {
    context.save();
    context.globalAlpha = look.opacity;
    context.strokeStyle = s.erase ? '#ffffff' : s.color;
    context.lineWidth = 2 * s.radius * view.scale;
    context.lineCap = 'round';
    context.lineJoin = 'round';
    context.beginPath();
    s.path.forEach((p, i) => (i === 0 ? context.moveTo(...map(...p)) : context.lineTo(...map(...p))));
    if (s.path.length === 1) context.lineTo(...map(...s.path[0]!));
    context.stroke();
    context.restore();
  }
  function box(context: CanvasRenderingContext2D, a: Point, b: Point): void {
    const [p, q] = [map(...a), map(...b)];
    context.strokeRect(Math.min(p[0], q[0]), Math.min(p[1], q[1]), Math.abs(p[0] - q[0]), Math.abs(p[1] - q[1]));
  }
  /** A prompt waiting for its answer: a dashed ring around it. */
  function pending(context: CanvasRenderingContext2D, p: Point): void {
    const [x, y] = map(...p);
    context.save();
    context.strokeStyle = '#facc15';
    context.lineWidth = 2;
    context.setLineDash([3, 3]);
    context.beginPath();
    context.arc(x, y, 10, 0, 2 * Math.PI);
    context.stroke();
    context.restore();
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

  /** Where the next corner goes: with Shift in steps of 45° from the last. */
  const aimed = (p: Point): Point => (shift && clicked.length > 0 ? constrainDrawing(clicked[clicked.length - 1]!, p) : placed(p));

  function handleAt(p: Point): { id: string; handle: string; at: Point } | null {
    const only = annotate?.only;
    if (!only || !editable || only.locked) return null;
    const overlay = annotations.find((a) => a.id === only.id)?.overlay;
    let best: { id: string; handle: string; at: Point } | null = null;
    let least = GRIP;
    for (const h of overlay?.handles ?? []) {
      const [x, y] = map(h.x, h.y);
      // A vertex wins over the place to insert one beside it, also from a little further.
      const d = Math.hypot(x - p[0], y - p[1]) + (h.role === 'insert' ? 3 : 0);
      if (d < least) [best, least] = [{ id: only.id, handle: h.id, at: [h.x, h.y] }, d];
    }
    return best;
  }

  /** The shape that is clicked has an inside: it ends where it began. */
  const closes = $derived(typed?.gesture.kind === 'clicks' && typed.gesture.min >= 3 && clicked.length > 0 && shut !== false);
  /** A click here ends the shape at its first point. */
  const closing = $derived.by(() => {
    if (!closes || !pointer || typed?.gesture.kind !== 'clicks' || clicked.length < typed.gesture.min) return false;
    const [a, b] = [map(...clicked[0]!), map(...pointer)];
    return Math.hypot(a[0] - b[0], a[1] - b[1]) <= GRIP;
  });
  const crossing = $derived(closes && pointer !== null && crosses(closing ? clicked.slice(1) : clicked, closing ? clicked[0]! : aimed(pointer)));
  /** The changed shape crosses itself, and did not before. */
  const spoiled = $derived.by(() => {
    const was = annotations.find((a) => a.id === preview?.id)?.overlay;
    return preview !== null && tangled(preview.overlay) && !tangled(was);
  });

  /** What is drawn or changed, in numbers, beside the hand. */
  const live = $derived.by<string | null>(() => {
    const g = gesture;
    if (refused) return refused;
    if (clicked.length > 0 && pointer) {
      if (crossing) return 'the outline crosses itself';
      if (closing) return `closes it, ${clicked.length} corners`;
      return dimensions([{ frame: '', shapes: [{ kind: 'polyline', points: [clicked[clicked.length - 1]!, aimed(pointer)], closed: false }] }]);
    }
    if (g?.kind === 'drag') return making ? dimensions([making]) : null;
    if (g?.kind === 'handle' && g.moved) return spoiled ? 'the outline crosses itself' : preview ? dimensions([preview.overlay]) : null;
    if (g?.kind === 'move' && g.moved) return `${(g.to[0] - g.from[0]).toFixed(1)}, ${(g.to[1] - g.from[1]).toFixed(1)} px`;
    return null;
  });

  /** The pointer says what a press does. */
  const cursor = $derived.by(() => {
    if (gesture?.kind === 'pan') return 'grabbing';
    if (space || !annotate) return 'grab';
    if (tool === 'brush' || tool === 'eraser') return 'none';
    if (tool !== 'select') return 'crosshair';
    const under = near;
    if (!under) return 'default';
    const handles = annotations.find((a) => a.id === under.id)?.overlay?.handles;
    const taken = handles?.find((h) => h.id === under.handle);
    if (!taken) return editable && selected.has(under.id) ? 'move' : 'pointer';
    const middle = handles?.find((h) => h.role === 'move');
    return cursorOf(taken, map(taken.x, taken.y), middle ? map(middle.x, middle.y) : null);
  });

  let shaping = false;
  /** Asks what the drag makes, one question at a time: it is drawn as it will be. */
  async function shape(): Promise<void> {
    const type = typed?.id;
    if (shaping || !type) return;
    shaping = true;
    let asked: Gesture | null = null;
    while (gesture?.kind === 'drag' && !gesture.box && gesture !== asked) {
      const g: Gesture & { kind: 'drag' } = gesture;
      asked = g;
      try {
        const literal = await data.app.backend.createGeometry(type, 'image', [g.from, g.to]);
        const [overlay] = await data.app.backend.literalOverlays(type, literal);
        if (overlay && gesture?.kind === 'drag') making = overlay;
      } catch {
        // Too small yet, or not a shape: the last one stays.
      }
    }
    shaping = false;
  }

  /** Once there are corners enough, the type says whether they have an inside. */
  async function enclosed(type: string, points: Point[]): Promise<void> {
    try {
      const literal = await data.app.backend.createGeometry(type, 'image', points);
      const overlays = await data.app.backend.literalOverlays(type, literal);
      if (typed?.id === type && clicked.length > 0 && overlays.length > 0) shut = overlays.some((o) => o.shapes.some((s) => s.kind === 'polyline' && s.closed));
    } catch {
      // Not a shape yet: the next corner asks again.
    }
  }

  /** What the arrows moved is one change once they rest. */
  let resting: ReturnType<typeof setTimeout> | undefined;
  const REST = 350;
  function rest(): void {
    clearTimeout(resting);
    if (gesture && 'keys' in gesture && gesture.keys) void up();
  }

  function down(e: PointerEvent): void {
    if (!image) return;
    rest();
    top?.focus();
    shift = e.shiftKey;
    refused = null;
    top?.setPointerCapture?.(e.pointerId);
    const p = local(e);
    const at = toImage(p);
    pressed = true;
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
        gesture = { kind: 'handle', id: handle.id, handle: handle.handle, start: handle.at, offset: [handle.at[0] - at[0], handle.at[1] - at[1]], to: handle.at, moved: false };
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
      making = null;
      gesture = { kind: 'drag', from, to: from, box: false };
    } else if (typed?.gesture.kind === 'click') void annotate.draw(typed.id, [placed(at)]);
    else if (typed?.gesture.kind === 'clicks') {
      pointer = at;
      // A click on the first point closes what is closed.
      if (closing) void finish();
      else if (e.detail < 2) {
        const to = aimed(at);
        if (clicked.length === 0) shut = null;
        // An edge that crosses another is not made, and said why.
        if (closes && crosses(clicked, to)) refuse('the outline would cross itself');
        else {
          clicked = [...clicked, to];
          if (shut === null && clicked.length >= typed.gesture.min) void enclosed(typed.id, clicked);
          if (clicked.length === typed.gesture.max) void finish();
        }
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
    shift = e.shiftKey;
    const g = gesture;
    if (!g) {
      const grip = tool === 'select' ? handleAt(p) : null;
      const id = grip?.id ?? (tool === 'select' && annotate ? annotationAt(annotations, at, REACH / view.scale) : null);
      const handle = grip?.handle ?? null;
      if (id !== (near?.id ?? null) || handle !== (near?.handle ?? null)) near = id === null ? null : { id, handle };
      return;
    }
    const apart = (from: Point) => Math.hypot(...([0, 1].map((i) => map(...from)[i]! - p[i]!) as Point)) >= STILL;
    if (g.kind === 'pan') {
      if (!g.moved && Math.hypot(p[0] - g.from[0], p[1] - g.from[1]) < STILL) return;
      look.view = { ...view, x: view.x + p[0] - g.from[0], y: view.y + p[1] - g.from[1] };
      gesture = { ...g, from: p, moved: true };
    } else if (g.kind === 'stroke') {
      // Every place the hand was, also between two pictures of the screen.
      const path = [...g.path];
      const between = e.getCoalescedEvents?.() ?? [];
      for (const sample of between.length > 0 ? between : [e]) {
        const q = toImage(local(sample));
        const last = path[path.length - 1]!;
        // Closer points than half a pixel say nothing new.
        if (Math.hypot(q[0] - last[0], q[1] - last[1]) * Math.max(1, view.scale) >= 0.5) path.push(q);
      }
      if (path.length > g.path.length) gesture = { ...g, path };
    } else if (g.kind === 'handle') {
      const role = annotations.find((a) => a.id === g.id)?.overlay?.handles?.find((h) => h.id === g.handle)?.role;
      const anchor = annotations.find((a) => a.id === g.id)?.overlay?.handles?.find((h) => h.role === 'move');
      // It keeps its distance from the hand.
      const free: Point = [at[0] + g.offset[0], at[1] + g.offset[1]];
      const to = e.shiftKey ? constrainHandle(role, g.start, anchor ? [anchor.x, anchor.y] : null, free) : placed(free, g.id);
      const moved = g.moved || apart(g.start);
      gesture = { ...g, to, moved };
      if (moved) void ask(g.id, g.handle, to);
    } else if (g.kind === 'move') {
      const to: Point = snap ? [g.from[0] + Math.round(at[0] - g.from[0]), g.from[1] + Math.round(at[1] - g.from[1])] : at;
      gesture = { ...g, to, moved: g.moved || apart(g.from) };
    } else {
      // With Shift a rectangle is a square, a line straight.
      gesture = { ...g, to: g.kind === 'frame' || g.box ? at : e.shiftKey ? constrainDrawing(g.from, at) : placed(at) };
      if (g.kind === 'drag' && !g.box) void shape();
    }
  }

  async function up(): Promise<void> {
    const g = gesture;
    pressed = false;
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
    if (g.kind === 'stroke') {
      // Drawn on until it is answered, and the next one can begin.
      gesture = null;
      await annotate.stroke(g.path, g.erase, color);
      return;
    }
    if (g.kind === 'handle' && g.moved) {
      // The last answer may still be on its way.
      while (asking) await new Promise((done) => setTimeout(done, 4));
      if (gesture !== g) return;
      if (spoiled) {
        cancel();
        refuse('Not changed: the outline would intersect itself');
        return;
      }
    }
    // Shown until the service has answered, so that nothing jumps back.
    if (g.kind === 'move' && g.moved) await annotate.translate(g.to[0] - g.from[0], g.to[1] - g.from[1]);
    else if (g.kind === 'handle' && g.moved) await annotate.change({ set: 'handle', handle: g.handle, to: g.to });
    else if (g.kind === 'drag' && (g.from[0] !== g.to[0] || g.from[1] !== g.to[1])) {
      if (g.box) void annotate.prompt({ corners: [g.from, g.to] });
      else if (typed) await annotate.draw(typed.id, [g.from, g.to]);
    }
    if (gesture !== g) return;
    gesture = null;
    preview = null;
    making = null;
  }

  /** Ends a shape made of several clicks. */
  async function finish(): Promise<void> {
    if (!annotate || typed?.gesture.kind !== 'clicks' || clicked.length < typed.gesture.min) return;
    const points = clicked;
    if (closes && crosses(points.slice(1), points[0]!)) {
      refuse('the last edge would cross the outline');
      return;
    }
    clicked = [];
    await annotate.draw(typed.id, points);
  }

  function wheel(e: WheelEvent): void {
    if (!image) return;
    e.preventDefault();
    // Two fingers pulled apart zoom, also with the brush in the hand; a wheel with Ctrl is meant for it.
    if ((e.ctrlKey || e.metaKey) && !pinched(e) && annotate && (tool === 'brush' || tool === 'eraser')) {
      // A stroke is as wide as it was begun.
      if (gesture?.kind !== 'stroke') annotate.radius = Math.min(500, Math.max(0.5, annotate.radius * Math.exp(-turned(e) / 400)));
      return;
    }
    const [x, y] = local(e);
    look.view = zoomAt(view, x, y, wheelFactor(e));
  }

  export function key(e: KeyboardEvent): void {
    const k = e.key.toLowerCase();
    const ctrl = e.ctrlKey || e.metaKey;
    const plain = !ctrl && !e.altKey;
    if (k === 'shift') {
      shift = true;
      return;
    }
    const arrow = plain ? nudge([0, 0], e.key, e.shiftKey ? 10 : 1) : null;
    // What the arrows moved is done before anything else happens.
    if (!arrow && k !== 'escape') rest();
    if (pressed && gesture && gesture.kind !== 'pan' && !['escape', ' ', '+', '=', '-'].includes(k)) {
      // In the middle of a gesture nothing else changes; taking back means the gesture.
      if (ctrl && k === 'z') cancel();
      e.preventDefault();
      e.stopPropagation();
      return;
    }
    if (k === ' ') space = true;
    else if (plain && k === '0') reset();
    else if (plain && (annotate ? e.code === 'Digit1' && e.shiftKey : k === '1')) actual();
    else if (plain && (k === '+' || k === '=')) look.view = zoomAt(view, size.width / 2, size.height / 2, ZOOM_STEP);
    else if (plain && k === '-') look.view = zoomAt(view, size.width / 2, size.height / 2, 1 / ZOOM_STEP);
    else if (!annotate) return;
    else if (k === 'escape') {
      if (!cancel()) {
        if (annotate.suggestion || annotate.positive.length > 0 || annotate.negative.length > 0) annotate.forgetPrompts();
        else if (annotate.selected.length > 0) annotate.select([]);
        else annotate.tool = 'select';
      }
    } else if (k === 'enter') {
      if (clicked.length > 0) void finish();
      else if (annotate.suggestion) void annotate.accept();
    } else if ((plain && k === 'n') || k === 'pagedown') void annotate.step(1);
    else if ((plain && k === 'p') || k === 'pageup') void annotate.step(-1);
    else if (ctrl && k === 'a') annotate.selectAll();
    else if (ctrl && k === 'c') annotate.copy();
    else if (plain && k === 'v') annotate.tool = 'select';
    else if (plain && /^[1-9]$/.test(k)) onclass?.(Number(k) - 1);
    else if (!editable) return;
    // While corners are clicked, taking away means the last of them.
    else if ((k === 'backspace' || k === 'delete' || (ctrl && k === 'z')) && clicked.length > 0) clicked = clicked.slice(0, -1);
    else if (k === 'delete' || k === 'backspace') void annotate.remove();
    else if (ctrl && k === 'v') void annotate.paste();
    else if (ctrl && k === 'd') void annotate.duplicate();
    else if (plain && k === 'b') annotate.tool = 'brush';
    else if (plain && k === 'e') annotate.tool = 'eraser';
    else if (plain && k === 'g' && annotate.only) annotate.tool = 'fill';
    // Suggested shapes are taken and struck with the keys of Label.
    else if (plain && (k === 'a' || k === 'x') && tool === 'select' && annotate.undecided.length > 0 && (annotate.selected.length === 0 || annotate.selected.every((id) => annotate.undecided.includes(id)))) void annotate.decide(k === 'a' ? 'accepted' : 'rejected');
    else if (plain && k === 'a' && annotate.points) annotate.tool = 'assist';
    else if (plain && k === 'r') {
      const types = annotate.typesOf(annotate.definition);
      const following = types[(types.findIndex((t) => t.id === typed?.id) + 1) % types.length];
      if (following) annotate.tool = { draw: following.id };
    }
    else if ((k === '[' || k === ']') && tool === 'select') annotate.takeNext(k === ']' ? 1 : -1);
    else if (k === '[') annotate.radius = Math.max(0.5, annotate.radius / 1.25);
    else if (k === ']') annotate.radius = Math.min(500, annotate.radius * 1.25);
    else if (arrow && annotate.selected.length > 0) {
      // However often the arrow is pressed: one movement, and one change when it rests.
      const { taken, only } = annotate;
      const g = gesture !== null && 'keys' in gesture && gesture.keys ? gesture : null;
      const held = annotate.selected.some((id) => annotate.annotations.get(id)?.locked);
      if (held) {
        e.preventDefault();
        return;
      }
      const from: Point = g ? g.to : taken ? [taken.x, taken.y] : [0, 0];
      const to: Point = [from[0] + arrow[0], from[1] + arrow[1]];
      if (taken && only) {
        gesture = { kind: 'handle', id: only.id, handle: taken.id, start: [taken.x, taken.y], offset: [0, 0], to, moved: true, keys: true };
        void ask(only.id, taken.id, to);
      } else gesture = { kind: 'move', from: [0, 0], to, moved: true, keys: true };
      clearTimeout(resting);
      resting = setTimeout(rest, REST);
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
    class="absolute inset-0 size-full touch-none -outline-offset-2!"
    style:cursor={cursor}
    tabindex="0"
    aria-label="{label}. Wheel zooms, dragging beside annotations moves, 0 fits."
    data-testid={testid}
    data-scale={view.scale}
    data-x={view.x}
    data-y={view.y}
    data-ready={picture.ready}
    data-problem={picture.problem ?? undefined}
    data-clicked={clicked.length}
    data-prompts={annotate ? annotate.positive.length + annotate.negative.length + (annotate.corners ? 1 : 0) : undefined}
    data-pending={annotate?.assisting ? 'true' : undefined}
    aria-busy={annotate?.assisting ? 'true' : undefined}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={() => void up()}
    onpointercancel={cancel}
    onpointerleave={() => {
      pointer = null;
      near = null;
    }}
    ondblclick={() => void finish()}
    oncontextmenu={(e) => e.preventDefault()}
    onwheel={wheel}
    onkeydown={key}
    onkeyup={(e) => {
      if (e.key === ' ') space = false;
      if (e.key === 'Shift') shift = false;
    }}
    onblur={() => {
      space = false;
      shift = false;
      rest();
    }}
  ></canvas>
  {#if picture.problem}<span class="ov-float ov-text pointer-events-none absolute top-2 left-2 max-w-[80%] px-2 py-1 text-xs text-destructive" role="alert" data-testid="picture-problem">{picture.problem}</span>{/if}
  {#if pointer && image}
    <span class="ov-float pointer-events-none absolute top-2 right-2 px-2 py-0.5 font-mono text-2xs tabular-nums">{pointer[0].toFixed(1)}, {pointer[1].toFixed(1)}</span>
    {#if live}
      {@const [x, y] = map(...pointer)}
      <span class="live" class:bad={crossing || spoiled || refused !== null} data-testid="annotate-live" style:left="{Math.min(x + 16, size.width - 160)}px" style:top="{y + 46 > size.height ? y - 34 : y + 18}px">{live}</span>
    {/if}
  {/if}
</div>

<style>
  .live {
    position: absolute;
    pointer-events: none;
    border-radius: 6px;
    padding: 1px 6px;
    background: var(--foreground);
    color: var(--background);
    font: var(--text-2xs) var(--font-mono);
    white-space: nowrap;
  }
  .live.bad {
    background: #b91c1c;
    color: #fff;
  }
</style>
