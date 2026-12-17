// Carrying a node from the tray to the canvas.
//
// Pointer events, not the browser's drag and drop. What follows the hand is one
// element whose transform is written in the pointer event itself: no reactive
// state, no easing, no new drawing of anything else. What is proposed (guides,
// a wire, a place in a wire) is found once per frame and is only drawn. Nothing
// is sent before the hand lets go, and then it is one command.
import { view } from './view.svelte';
import type { useSvelteFlow } from '@xyflow/svelte';
import { HEAD, WIDTH, fits, graph, needed, type GNode, type NodeDef, type PortDef } from './graph.svelte';

type Flow = ReturnType<typeof useSvelteFlow>;
export interface P { x: number; y: number }
export interface Guide { axis: 'x' | 'y'; at: number; from: number; to: number }
export interface Wire { from: P; to: P; hue: PortDef }
export type Target =
  | { kind: 'wire'; edge: string; in: string; out: string; place: P }
  | { kind: 'near'; wires: { from: string; out: string; to: string; in: string }[] };
export type Phase = 'idle' | 'pressed' | 'held' | 'returning' | 'settling';

const START = 4; // pixels before a press is a drag
const MAGNET = 7; // pixels from a guide at which it holds, 11 to let go
const WIRE = 20; // pixels from a wire at which it opens
const GAP = 74; // between columns
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.classList.contains('still');

class Carry {
  phase = $state<Phase>('idle');
  def = $state.raw<NodeDef | null>(null);
  over = $state(false);
  target = $state.raw<Target | null>(null);
  guides = $state.raw<Guide[]>([]);
  ghosts = $state.raw<Wire[]>([]);
  /** Where it would lie: told only when that is not under the hand. */
  landing = $state.raw<P | null>(null);
  /** Nodes that would make room, and by how much. */
  room = $state.raw<{ ids: ReadonlySet<string>; by: number }>({ ids: new Set(), by: 0 });
  /** Placed, and drawn by the hand's element until that has arrived. */
  arriving = $state<string | null>(null);
  zoom = $state(1);
  /** From the movement of the hand to the element moved, in ms. */
  delays: number[] = [];

  element: HTMLElement | null = null;
  inner: HTMLElement | null = null;
  flow: Flow | null = null;
  canvas: HTMLElement | null = null;

  #tile: HTMLElement | null = null;
  #down: P = { x: 0, y: 0 };
  #hand: P = { x: 0, y: 0 };
  #hold: P = { x: 0, y: 0 }; // what the hand holds, in the node's own pixels
  #offset: P = { x: 0, y: 0 }; // what a guide adds, in pixels of the window
  #shown: P = { x: 0, y: 0 };
  #free = false;
  #armed = false;
  #frame = 0;
  #last = 0;
  #pointer = 0;
  #paths: { id: string; from: string; to: string; points: P[] }[] = [];
  #fly: Animation | null = null;
  #stop: AbortController | null = null;

  get fake(): GNode { return { id: '·', def: this.def!, inputs: {}, x: 0, y: 0 }; }

  press(event: PointerEvent, def: NodeDef) {
    if (event.button !== 0 || !this.flow) return;
    this.#fly?.cancel();
    this.#finish();
    this.#tile = event.currentTarget as HTMLElement;
    this.#tile.setPointerCapture(event.pointerId);
    this.#pointer = event.pointerId;
    this.def = def;
    this.phase = 'pressed';
    this.#down = this.#hand = { x: event.clientX, y: event.clientY };
    this.#stop = new AbortController();
    const on = { signal: this.#stop.signal };
    const tile = this.#tile;
    tile.addEventListener('pointermove', (e) => this.#move(e), on);
    tile.addEventListener('pointerup', (e) => (e.pointerId === this.#pointer ? this.#up() : undefined), on);
    tile.addEventListener('pointercancel', () => this.cancel(), on);
    tile.addEventListener('lostpointercapture', () => this.cancel(), on);
    window.addEventListener('blur', () => this.cancel(), on);
    window.addEventListener('keydown', (e) => {
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); this.cancel(); }
      if (e.key === 'Alt') { e.preventDefault(); this.#free = true; }
    }, { ...on, capture: true });
    window.addEventListener('keyup', (e) => { if (e.key === 'Alt') this.#free = false; }, { ...on, capture: true });
  }

  #move(event: PointerEvent) {
    if (event.pointerId !== this.#pointer) return;
    this.#hand = { x: event.clientX, y: event.clientY };
    this.#free = event.altKey;
    if (this.phase === 'pressed' && Math.hypot(this.#hand.x - this.#down.x, this.#hand.y - this.#down.y) > START) this.#pickUp();
    if (this.phase !== 'held') return;
    this.#draw();
    if (this.delays.length < 5000) this.delays.push(performance.now() - event.timeStamp);
  }

  #pickUp() {
    const row = this.#tile!.getBoundingClientRect();
    this.zoom = this.flow!.getZoom();
    // The hand keeps the place it took the row by.
    this.#hold = { x: Math.min(WIDTH - 12, Math.max(12, ((this.#down.x - row.left) / row.width) * WIDTH)), y: HEAD / 2 };
    this.#offset = { x: 0, y: 0 };
    this.#armed = false;
    this.#sample();
    this.phase = 'held';
    this.delays = [];
    document.body.style.cursor = 'grabbing';
    this.#last = performance.now();
    this.#frame = requestAnimationFrame(this.#tick);
    queueMicrotask(() => {
      this.#draw();
      if (still() || !this.inner) return;
      // The row becomes the head of the node, the body unrolls below it.
      const from = row.width / (WIDTH * this.zoom);
      const high = this.inner.offsetHeight;
      this.inner.style.transformOrigin = `${this.#hold.x}px ${this.#hold.y}px`;
      this.inner.animate(
        [{ transform: `scale(${from})`, clipPath: `inset(0 0 ${high - HEAD}px 0 round 4px)`, opacity: 0.6 }, { transform: 'none', clipPath: 'inset(-40px -40px -60px -40px round 4px)', opacity: 1 }],
        { duration: 110, easing: 'cubic-bezier(0.2, 0.7, 0.2, 1)' },
      );
    });
  }

  /** The only thing done for every movement. */
  #draw() {
    this.#shown = { x: this.#hand.x - this.#hold.x * this.zoom + this.#offset.x, y: this.#hand.y - this.#hold.y * this.zoom + this.#offset.y };
    if (this.element) this.element.style.transform = `translate3d(${this.#shown.x}px, ${this.#shown.y}px, 0) scale(${this.zoom})`;
  }

  #tick = (now: number) => {
    if (this.phase !== 'held') return;
    const passed = Math.min(50, now - this.#last);
    this.#last = now;
    // What a panel covers is not the canvas.
    const all = this.canvas!.getBoundingClientRect();
    const box = new DOMRect(all.x + view.under.left, all.y, all.width - view.under.left - view.under.right, all.height);
    const { x, y } = this.#hand;
    const over = x > box.left && x < box.right && y > box.top && y < box.bottom;
    if (over !== this.over) this.over = over;
    if (over) this.#pan(box, passed);
    const want = over ? this.#propose() : { x: 0, y: 0 };
    if (!over) this.#clear();
    // The magnet takes hold within three or four frames. The hand itself is never slowed.
    const share = still() ? 1 : 1 - Math.exp(-passed / 22);
    const next = { x: this.#offset.x + (want.x - this.#offset.x) * share, y: this.#offset.y + (want.y - this.#offset.y) * share };
    if (Math.abs(next.x - want.x) < 0.2) next.x = want.x;
    if (Math.abs(next.y - want.y) < 0.2) next.y = want.y;
    if (next.x !== this.#offset.x || next.y !== this.#offset.y) {
      this.#offset = next;
      this.#draw();
    }
    this.#frame = requestAnimationFrame(this.#tick);
  };

  /** Near the edge the canvas comes along, once the hand has been further in. */
  #pan(box: DOMRect, passed: number) {
    const edge = 44;
    const { x, y } = this.#hand;
    const into = (low: number, high: number, v: number) => (v < low + edge ? (low + edge - v) / edge : v > high - edge ? -(v - high + edge) / edge : 0);
    const by = { x: into(box.left, box.right, x), y: into(box.top, box.bottom, y) };
    if (by.x === 0 && by.y === 0) this.#armed = true;
    if (!this.#armed || (by.x === 0 && by.y === 0)) return;
    const v = this.flow!.getViewport();
    void this.flow!.setViewport({ ...v, x: v.x + by.x * Math.abs(by.x) * passed * 0.9, y: v.y + by.y * Math.abs(by.y) * passed * 0.9 });
  }

  /** Every wire as points of the graph, taken once when the hand closes. */
  #sample() {
    this.#paths = graph.edges.filter((e) => !e.told).flatMap((e) => {
      const path = this.canvas?.querySelector<SVGPathElement>(`.svelte-flow__edge[data-id="${CSS.escape(e.id)}"] .svelte-flow__edge-path`);
      if (!path) return [];
      const long = path.getTotalLength();
      const n = Math.max(2, Math.ceil(long / 14));
      return [{ id: e.id, from: e.from, to: e.to, points: Array.from({ length: n + 1 }, (_, i) => { const p = path.getPointAtLength((long * i) / n); return { x: p.x, y: p.y }; }) }];
    });
  }

  #clear() {
    if (this.target) this.target = null;
    if (this.guides.length) this.guides = [];
    if (this.ghosts.length) this.ghosts = [];
    if (this.landing) this.landing = null;
    if (this.room.by) this.room = { ids: new Set(), by: 0 };
  }

  /** What a drop here would do. Returns what a guide moves it by, in pixels. */
  #propose(): P {
    if (this.#free) {
      this.#clear();
      return { x: 0, y: 0 };
    }
    const flow = this.flow!;
    const node = this.fake;
    const raw = flow.screenToFlowPosition({ x: this.#hand.x - this.#hold.x * this.zoom, y: this.#hand.y - this.#hold.y * this.zoom });
    const high = graph.height(node);
    const pixel = 1 / this.zoom;

    const opened = this.#wireUnder(raw, pixel);
    if (opened) {
      this.target = opened.target;
      this.landing = opened.target.place;
      this.room = opened.room;
      this.ghosts = opened.ghosts;
      if (this.guides.length) this.guides = [];
      return { x: 0, y: 0 };
    }
    if (this.landing) this.landing = null;
    if (this.room.by) this.room = { ids: new Set(), by: 0 };

    // Guides: the edges of nodes around, held a little longer than they catch.
    const was = { x: this.guides.find((g) => g.axis === 'x'), y: this.guides.find((g) => g.axis === 'y') };
    const around = graph.nodes.filter((n) => Math.abs(n.x - raw.x) < 1100 && Math.abs(n.y - raw.y) < 700);
    const best = { x: (was.x ? 11 : MAGNET) * pixel, y: (was.y ? 11 : MAGNET) * pixel };
    let gx: { by: number; n: GNode } | null = null;
    let gy: { by: number; n: GNode } | null = null;
    for (const n of around) {
      if (Math.abs(n.x - raw.x) < best.x) { best.x = Math.abs(n.x - raw.x); gx = { by: n.x - raw.x, n }; }
      if (Math.abs(n.y - raw.y) < best.y) { best.y = Math.abs(n.y - raw.y); gy = { by: n.y - raw.y, n }; }
    }
    const at = { x: raw.x + (gx?.by ?? 0), y: raw.y + (gy?.by ?? 0) };
    const guides: Guide[] = [];
    if (gx) { const on = around.filter((n) => Math.abs(n.x - gx.n.x) < 0.5); guides.push({ axis: 'x', at: gx.n.x, from: Math.min(at.y, ...on.map((n) => n.y)) - 12, to: Math.max(at.y + high, ...on.map((n) => n.y + graph.height(n))) + 12 }); }
    if (gy) { const on = around.filter((n) => Math.abs(n.y - gy.n.y) < 0.5); guides.push({ axis: 'y', at: gy.n.y, from: Math.min(at.x, ...on.map((n) => n.x)) - 12, to: Math.max(at.x + WIDTH, ...on.map((n) => n.x + WIDTH)) + 12 }); }
    if (JSON.stringify(guides) !== JSON.stringify(this.guides)) this.guides = guides;

    const near = this.#near(node, at, pixel);
    this.target = near.wires.length ? { kind: 'near', wires: near.wires } : null;
    this.ghosts = near.ghosts;
    return { x: (gx?.by ?? 0) * this.zoom, y: (gy?.by ?? 0) * this.zoom };
  }

  #wireUnder(raw: P, pixel: number) {
    const head = { x: raw.x + WIDTH / 2, y: raw.y + HEAD / 2 };
    const hand = this.flow!.screenToFlowPosition(this.#hand);
    const opened = this.target?.kind === 'wire' ? this.target.edge : null;
    let best: { id: string; far: number } | null = null;
    for (const path of this.#paths) for (const p of path.points) {
      const shift = this.room.ids.has(path.to) && path.id !== opened ? this.room.by : 0;
      const far = Math.min(Math.hypot(p.x + shift - head.x, p.y - head.y), Math.hypot(p.x + shift - hand.x, p.y - hand.y));
      if (far < (path.id === opened ? WIRE * 1.8 : WIRE) * pixel && (!best || far < best.far)) best = { id: path.id, far };
    }
    if (!best) return null;
    const edge = graph.edges.find((e) => e.id === best!.id);
    const [from, to] = [graph.node(edge?.from ?? ''), graph.node(edge?.to ?? '')];
    if (!edge || !from || !to) return null;
    const type = from.def.outputs.find((p) => p.id === edge.out)?.type;
    const wanted = to.def.inputs.find((p) => p.id === edge.in)?.type;
    if (!type || !wanted) return null;
    const into = this.def!.inputs.find((p) => needed(p) && fits(type, p.type));
    const out = this.def!.outputs.find((p) => fits(p.type, wanted));
    if (!into || !out) return null;
    const node = this.fake;
    const a = add(from, graph.port(from, 'out', edge.out));
    const b = add(to, graph.port(to, 'in', edge.in));
    const high = (graph.port(node, 'in', into.id).y + graph.port(node, 'out', out.id).y) / 2;
    const least = 2 * GAP + WIDTH;
    const by = Math.max(0, Math.round(least - (b.x - a.x)));
    // On a long wire it lies where the hand is, beside what is there already.
    const x = by > 0 ? a.x + GAP : Math.min(b.x - GAP - WIDTH, Math.max(a.x + GAP, raw.x));
    const along = (x + WIDTH / 2 - a.x) / Math.max(1, b.x - a.x);
    const wish = a.y + (b.y - a.y) * (3 * along ** 2 - 2 * along ** 3) - high;
    const tall = graph.height(node);
    const taken = (y: number) => by === 0 && graph.nodes.some((n) => n.x < x + WIDTH + 12 && n.x + WIDTH + 12 > x && n.y < y + tall + 12 && n.y + graph.height(n) + 12 > y);
    let y = wish;
    for (let far = 0; far < 900 && taken(y); far += 8) y = [wish - far, wish + far].find((v) => !taken(v)) ?? y;
    const place = { x: Math.round(x), y: Math.round(y) };
    const ids = new Set<string>();
    const follow = (id: string) => { if (!ids.has(id)) { ids.add(id); for (const e of graph.edges) if (e.from === id && (graph.node(e.to)?.x ?? 0) > from.x) follow(e.to); } };
    if (by > 0) follow(to.id);
    return {
      target: { kind: 'wire', edge: edge.id, in: into.id, out: out.id, place } satisfies Target,
      room: { ids, by },
      ghosts: [
        { from: a, to: add(place, graph.port(node, 'in', into.id)), hue: into },
        { from: add(place, graph.port(node, 'out', out.id)), to: { x: b.x + by, y: b.y }, hue: out },
      ],
    };
  }

  /** A free port it belongs to, close by: to its left for an input, to its right for an output. */
  #near(node: GNode, at: P, pixel: number) {
    const reach = 170 * pixel;
    const wires: { from: string; out: string; to: string; in: string }[] = [];
    const ghosts: Wire[] = [];
    const rows = graph.rows(node);
    const into = rows.ins.find((p) => needed(p) && typeof p.type === 'string');
    if (into) {
      const here = add(at, graph.port(node, 'in', into.id));
      let best: { n: GNode; p: PortDef; point: P; far: number } | null = null;
      for (const n of graph.nodes) for (const p of graph.rows(n).outs) {
        if (typeof p.type === 'object' && 'var' in p.type) continue;
        const point = add(n, graph.port(n, 'out', p.id));
        const far = Math.hypot(here.x - point.x, (here.y - point.y) * 1.6);
        if (here.x > point.x + 8 && far < reach && fits(p.type, into.type) && (!best || far < best.far)) best = { n, p, point, far };
      }
      if (best) { wires.push({ from: best.n.id, out: best.p.id, to: node.id, in: into.id }); ghosts.push({ from: best.point, to: here, hue: into }); }
    }
    const out = rows.outs[0];
    if (out && !(typeof out.type === 'object' && 'var' in out.type)) {
      const here = add(at, graph.port(node, 'out', out.id));
      let best: { n: GNode; p: PortDef; point: P; far: number } | null = null;
      for (const n of graph.nodes) for (const p of graph.rows(n).ins) {
        if (n.inputs[p.id]) continue;
        const point = add(n, graph.port(n, 'in', p.id));
        const far = Math.hypot(here.x - point.x, (here.y - point.y) * 1.6);
        if (point.x > here.x + 8 && far < reach && fits(out.type, p.type) && (!best || far < best.far)) best = { n, p, point, far };
      }
      if (best) { wires.push({ from: node.id, out: out.id, to: best.n.id, in: best.p.id }); ghosts.push({ from: here, to: best.point, hue: out }); }
    }
    return { wires, ghosts };
  }

  #up() {
    if (this.phase === 'pressed') return this.#finish();
    if (this.phase !== 'held') return;
    if (!this.over) return this.cancel();
    const raw = this.flow!.screenToFlowPosition({ x: this.#shown.x, y: this.#shown.y });
    // The guide holds exactly, whatever the magnet had still to go.
    const gx = this.guides.find((g) => g.axis === 'x');
    const gy = this.guides.find((g) => g.axis === 'y');
    const target = this.target;
    const at = target?.kind === 'wire' ? target.place : { x: gx ? gx.at : raw.x, y: gy ? gy.at : raw.y };
    const def = this.def!;
    let id: string;
    if (target?.kind === 'wire') {
      const edge = graph.edges.find((e) => e.id === target.edge)!;
      const { ids, by } = this.room;
      if (by > 0) graph.nodes = graph.nodes.map((n) => (ids.has(n.id) ? { ...n, x: n.x + by } : n));
      const before = by > 0 ? graph.nodes.map((n) => (ids.has(n.id) ? { ...n, x: n.x - by } : n)) : null;
      id = graph.place(def, at, (me) => [{ from: edge.from, out: edge.out, to: me, in: target.in }, { from: me, out: target.out, to: edge.to, in: edge.in }]);
      // Making room is part of the same step.
      if (before) graph.past = graph.past.map((step, i) => (i === graph.past.length - 1 ? { ...step, nodes: before } : step));
    } else {
      id = graph.place(def, at, (me) => (target?.kind === 'near' ? target.wires.map((w) => ({ from: w.from === '·' ? me : w.from, out: w.out, to: w.to === '·' ? me : w.to, in: w.in })) : []));
    }
    this.arriving = id;
    const end = this.flow!.flowToScreenPosition(at);
    this.#let();
    this.phase = 'settling';
    this.#clear();
    void this.#flyTo(`translate3d(${end.x}px, ${end.y}px, 0) scale(${this.zoom})`, 130, 1);
  }

  cancel() {
    if (this.phase === 'pressed') return this.#finish();
    if (this.phase !== 'held') return;
    const row = this.#tile?.getBoundingClientRect();
    this.#let();
    this.phase = 'returning';
    this.#clear();
    const small = row ? row.width / WIDTH : this.zoom;
    void this.#flyTo(row ? `translate3d(${row.left}px, ${row.top}px, 0) scale(${small})` : this.element!.style.transform, 150, 0);
  }

  /** The way there belongs to the eye: what was decided has already happened. */
  async #flyTo(transform: string, duration: number, opacity: number) {
    const element = this.element;
    if (element && !still()) {
      this.#fly = element.animate([{ transform: element.style.transform, opacity: 1 }, { transform, opacity }], { duration, easing: 'cubic-bezier(0.2, 0.7, 0.2, 1)', fill: 'forwards' });
      await this.#fly.finished.catch(() => undefined);
    }
    if (this.phase === 'settling' || this.phase === 'returning') this.#finish();
  }

  #let() {
    this.#stop?.abort();
    this.#stop = null;
    cancelAnimationFrame(this.#frame);
    document.body.style.cursor = '';
    if (this.#tile?.hasPointerCapture(this.#pointer)) this.#tile.releasePointerCapture(this.#pointer);
    this.over = false;
  }
  #finish() {
    if (this.#stop) this.#let();
    this.#clear();
    this.arriving = null;
    this.phase = 'idle';
    this.def = null;
    this.#fly = null;
  }
}
const add = (a: P, b: P): P => ({ x: a.x + b.x, y: a.y + b.y });
export const carry = new Carry();
