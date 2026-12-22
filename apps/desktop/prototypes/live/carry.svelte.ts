// Carrying a node from the library to the live graph: the gesture of the
// workbench (`shared/carry.svelte.ts`), with the same distances and times.
//
// Pointer events, not the browser's drag and drop. What follows the hand is one
// element whose transform is written in the pointer event itself. What is
// proposed (guides, a wire to a port close by, a place in a wire) is found once
// per frame. Nothing is kept before the hand lets go, and then it is one step.
//
// What the live graph adds lies on top and changes nothing of the gesture: a
// wire that opens shows the node in it as it would be, and a hand that rests
// beside a port shows the same there.
import type { useSvelteFlow } from '@xyflow/svelte';
import { KINDS, kindOf, reads, type Kind } from './engine';
import { WIDTH, live, type Point, type Wire } from './live.svelte';
import { HEAD, HUE, needed, shape } from './shape';

type Flow = ReturnType<typeof useSvelteFlow>;
export interface Guide { axis: 'x' | 'y'; at: number; from: number; to: number }
export interface Ghost { from: Point; to: Point; hue: string }
/** `ME` in a wire is the node in the hand. */
export const ME = '·';
export type Target = { kind: 'wire'; id: string } | { kind: 'near'; wires: Wire[] };
export type Phase = 'idle' | 'pressed' | 'held' | 'returning' | 'settling';
interface PortAt { node: string; port: string; out: boolean; type: string; free: boolean; x: number; y: number }

const START = 4; // pixels before a press is a drag
const MAGNET = 7; // pixels from a guide at which it holds, 11 to let go
const WIRE = 20; // pixels from a wire at which it opens
const REST = 150; // ms of rest before the graph shows what a port close by would give
const still = () => matchMedia('(prefers-reduced-motion: reduce)').matches || document.documentElement.classList.contains('still');
const add = (a: Point, b: Point): Point => ({ x: a.x + b.x, y: a.y + b.y });

class Carry {
  phase = $state<Phase>('idle');
  kind = $state<string | null>(null);
  over = $state(false);
  target = $state.raw<Target | null>(null);
  guides = $state.raw<Guide[]>([]);
  ghosts = $state.raw<Ghost[]>([]);
  /** The graph draws the node as it would be: what the hand holds steps back. */
  shown = $state(false);
  zoom = $state(1);

  element: HTMLElement | null = null;
  inner: HTMLElement | null = null;
  flow: Flow | null = null;
  canvas: HTMLElement | null = null;
  /** The wires of the workflow, by the name the graph draws them under. */
  kept: () => ReadonlyMap<string, Wire> = () => new Map();
  /** The press that ended carried the node: it is not a press on its row. */
  took = false;

  #tile: HTMLElement | null = null;
  #down: Point = { x: 0, y: 0 };
  #hand: Point = { x: 0, y: 0 };
  #hold: Point = { x: 0, y: 0 }; // what the hand holds, in the node's own pixels
  #offset: Point = { x: 0, y: 0 }; // what a guide adds, in pixels of the window
  #at: Point = { x: 0, y: 0 }; // where its corner is drawn, in pixels of the window
  #free = false;
  #armed = false;
  #frame = 0;
  #last = 0;
  #pointer = 0;
  #paths: { id: string; points: Point[] }[] = [];
  #ports: PortAt[] = [];
  #boxes: { x: number; y: number; high: number }[] = [];
  /** Where in the opened wire the graph shows the node. */
  #offered: Point | null = null;
  #rest = 0;
  #rested: { at: Point; key: string } | null = null;
  #fly: Animation | null = null;
  #stop: AbortController | null = null;

  get #def(): Kind { return KINDS[this.kind!]!; }

  press(event: PointerEvent, kind: string) {
    if (event.button !== 0 || !this.flow || !KINDS[kind]) return;
    this.#fly?.cancel();
    this.#finish();
    this.took = false;
    this.#tile = event.currentTarget as HTMLElement;
    try { this.#tile.setPointerCapture(event.pointerId); } catch { /* a pointer that is already gone */ }
    this.#pointer = event.pointerId;
    this.kind = kind;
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
  }

  #pickUp() {
    const row = this.#tile!.getBoundingClientRect();
    this.zoom = this.flow!.getZoom();
    this.took = true;
    // The hand keeps the place it took the row by.
    this.#hold = { x: Math.min(WIDTH - 12, Math.max(12, ((this.#down.x - row.left) / row.width) * WIDTH)), y: HEAD / 2 };
    this.#offset = { x: 0, y: 0 };
    this.#armed = false;
    live.closeMenu();
    live.lift(this.kind!);
    this.#sample();
    this.phase = 'held';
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
    this.#at = { x: this.#hand.x - this.#hold.x * this.zoom + this.#offset.x, y: this.#hand.y - this.#hold.y * this.zoom + this.#offset.y };
    if (this.element) this.element.style.transform = `translate3d(${this.#at.x}px, ${this.#at.y}px, 0) scale(${this.zoom})`;
  }

  #tick = (now: number) => {
    if (this.phase !== 'held') return;
    const passed = Math.min(50, now - this.#last);
    this.#last = now;
    const box = this.canvas!.getBoundingClientRect();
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

  /** The wires it may go into, the ports and the nodes, as points of the graph: taken once when the hand closes. */
  #sample() {
    const flow = this.flow!;
    const canvas = this.canvas!;
    this.#paths = [...this.kept()].filter(([, w]) => live.takes(w)).flatMap(([id]) => {
      const path = canvas.querySelector<SVGPathElement>(`.svelte-flow__edge[data-id="${CSS.escape(id)}"] .svelte-flow__edge-path`);
      if (!path) return [];
      const long = path.getTotalLength();
      const n = Math.max(2, Math.ceil(long / 14));
      return [{ id, points: Array.from({ length: n + 1 }, (_, i) => { const p = path.getPointAtLength((long * i) / n); return { x: p.x, y: p.y }; }) }];
    });
    this.#ports = [...canvas.querySelectorAll<HTMLElement>('.svelte-flow__node .svelte-flow__handle')].flatMap((el): PortAt[] => {
      const node = live.node(el.closest<HTMLElement>('.svelte-flow__node')?.dataset.id ?? '');
      const port = el.dataset.handleid;
      const out = el.classList.contains('source');
      const def = node && kindOf(node)[out ? 'outputs' : 'inputs'].find((p) => p.id === port);
      if (!node || !port || !def) return [];
      const r = el.getBoundingClientRect();
      return [{ node: node.id, port, out, type: def.type, free: out || (!node.inputs[port] && needed(def)), ...flow.screenToFlowPosition({ x: r.left + r.width / 2, y: r.top + r.height / 2 }) }];
    });
    this.#boxes = [...canvas.querySelectorAll<HTMLElement>('.svelte-flow__node')].flatMap((el) => {
      const at = live.places[el.dataset.id ?? ''];
      return at ? [{ x: at.x, y: at.y, high: el.offsetHeight }] : [];
    });
  }

  #unlook() {
    clearTimeout(this.#rest);
    this.#rested = null;
    if (this.shown) this.shown = false;
    if (live.hand?.kind === 'add') live.drop('add');
  }
  #clear() {
    this.#unlook();
    if (this.target?.kind === 'wire') { live.drop('insert'); this.#offered = null; }
    if (this.target) this.target = null;
    if (this.guides.length) this.guides = [];
    if (this.ghosts.length) this.ghosts = [];
  }

  /** Where its corner would lie in the graph: a guide holds exactly, whatever the magnet had still to go. */
  #place(): Point {
    const raw = this.flow!.screenToFlowPosition(this.#at);
    const gx = this.guides.find((g) => g.axis === 'x');
    const gy = this.guides.find((g) => g.axis === 'y');
    return { x: gx ? gx.at : raw.x, y: gy ? gy.at : raw.y };
  }

  /** What a drop here would do. Returns what a guide moves it by, in pixels. */
  #propose(): Point {
    if (this.#free) {
      this.#clear();
      return { x: 0, y: 0 };
    }
    const flow = this.flow!;
    const raw = flow.screenToFlowPosition({ x: this.#hand.x - this.#hold.x * this.zoom, y: this.#hand.y - this.#hold.y * this.zoom });
    const pixel = 1 / this.zoom;

    const opened = this.#wireUnder(raw, pixel);
    if (opened) {
      this.#unlook();
      const fresh = this.target?.kind !== 'wire' || this.target.id !== opened.id;
      // The graph shows the node in the wire at once, and again when the hand has gone on along it.
      if (fresh || !this.#offered || Math.hypot(opened.point.x - this.#offered.x, opened.point.y - this.#offered.y) > 14) {
        this.#offered = opened.point;
        live.into(this.kept().get(opened.id)!, opened.point);
      }
      if (fresh) this.target = { kind: 'wire', id: opened.id };
      if (this.guides.length) this.guides = [];
      if (this.ghosts.length) this.ghosts = [];
      const shown = live.hand?.kind === 'insert';
      if (shown !== this.shown) this.shown = shown;
      return { x: 0, y: 0 };
    }
    if (this.target?.kind === 'wire') {
      live.drop('insert');
      this.#offered = null;
      this.target = null;
      if (this.shown) this.shown = false;
    }

    // Guides: the edges of nodes around, held a little longer than they catch.
    const sh = shape(this.#def, live.density);
    const was = { x: this.guides.find((g) => g.axis === 'x'), y: this.guides.find((g) => g.axis === 'y') };
    const around = this.#boxes.filter((n) => Math.abs(n.x - raw.x) < 1100 && Math.abs(n.y - raw.y) < 700);
    const best = { x: (was.x ? 11 : MAGNET) * pixel, y: (was.y ? 11 : MAGNET) * pixel };
    let gx: { by: number; at: number } | null = null;
    let gy: { by: number; at: number } | null = null;
    for (const n of around) {
      if (Math.abs(n.x - raw.x) < best.x) { best.x = Math.abs(n.x - raw.x); gx = { by: n.x - raw.x, at: n.x }; }
      if (Math.abs(n.y - raw.y) < best.y) { best.y = Math.abs(n.y - raw.y); gy = { by: n.y - raw.y, at: n.y }; }
    }
    const at = { x: raw.x + (gx?.by ?? 0), y: raw.y + (gy?.by ?? 0) };
    const guides: Guide[] = [];
    if (gx) { const g = gx; const on = around.filter((n) => Math.abs(n.x - g.at) < 0.5); guides.push({ axis: 'x', at: g.at, from: Math.min(at.y, ...on.map((n) => n.y)) - 12, to: Math.max(at.y + sh.height, ...on.map((n) => n.y + n.high)) + 12 }); }
    if (gy) { const g = gy; const on = around.filter((n) => Math.abs(n.y - g.at) < 0.5); guides.push({ axis: 'y', at: g.at, from: Math.min(at.x, ...on.map((n) => n.x)) - 12, to: Math.max(at.x + WIDTH, ...on.map((n) => n.x + WIDTH)) + 12 }); }
    if (JSON.stringify(guides) !== JSON.stringify(this.guides)) this.guides = guides;

    const near = this.#near(at, pixel);
    const key = JSON.stringify(near.wires);
    if (key !== JSON.stringify(this.target?.kind === 'near' ? this.target.wires : [])) this.target = near.wires.length ? { kind: 'near', wires: near.wires } : null;
    this.#resting(key, near.wires);
    // While the graph shows the node, its own wires say what the ghosts said.
    const ghosts = this.shown ? [] : near.ghosts;
    if (ghosts.length || this.ghosts.length) this.ghosts = ghosts;
    return { x: (gx?.by ?? 0) * this.zoom, y: (gy?.by ?? 0) * this.zoom };
  }

  /** A hand that rests beside a port it would connect to: the graph shows the node there, with what it would give. */
  #resting(key: string, wires: Wire[]) {
    if (!wires.length) { if (this.#rested || this.shown) this.#unlook(); return; }
    const r = this.#rested;
    if (r && r.key === key && Math.hypot(this.#hand.x - r.at.x, this.#hand.y - r.at.y) <= 3) return;
    this.#unlook();
    this.#rested = { at: this.#hand, key };
    this.#rest = window.setTimeout(() => {
      if (this.phase !== 'held' || this.target?.kind !== 'near') return;
      const hand = live.beside(this.kind!, this.#place(), this.target.wires);
      if (!hand) return;
      live.propose(hand);
      this.shown = true;
      this.ghosts = [];
    }, REST);
  }

  /** The wire under the head of the node or under the hand, and the point of it that is nearest. */
  #wireUnder(raw: Point, pixel: number): { id: string; point: Point } | null {
    const head = { x: raw.x + WIDTH / 2, y: raw.y + HEAD / 2 };
    const hand = this.flow!.screenToFlowPosition(this.#hand);
    const opened = this.target?.kind === 'wire' ? this.target.id : null;
    let best: { id: string; far: number; point: Point } | null = null;
    for (const path of this.#paths) for (const p of path.points) {
      const far = Math.min(Math.hypot(p.x - head.x, p.y - head.y), Math.hypot(p.x - hand.x, p.y - hand.y));
      if (far < (path.id === opened ? WIRE * 1.8 : WIRE) * pixel && (!best || far < best.far)) best = { id: path.id, far, point: p };
    }
    return best && this.kept().has(best.id) ? { id: best.id, point: best.point } : null;
  }

  /** A free port it belongs to, close by: to its left for an input, to its right for an output. */
  #near(at: Point, pixel: number) {
    const reach = 170 * pixel;
    const wires: Wire[] = [];
    const ghosts: Ghost[] = [];
    const sh = shape(this.#def, live.density);
    const into = sh.ins.find(needed);
    let reading = '';
    if (into) {
      const here = add(at, into);
      let best: { p: PortAt; far: number } | null = null;
      for (const p of this.#ports) {
        if (!p.out || p.type !== into.type) continue;
        const far = Math.hypot(here.x - p.x, (here.y - p.y) * 1.6);
        if (here.x > p.x + 8 && far < reach && (!best || far < best.far)) best = { p, far };
      }
      if (best) { reading = best.p.node; wires.push({ from: best.p.node, out: best.p.port, to: ME, port: into.id }); ghosts.push({ from: { x: best.p.x, y: best.p.y }, to: here, hue: HUE[into.type] }); }
    }
    const out = sh.outs[0];
    if (out) {
      const here = add(at, out);
      let best: { p: PortAt; far: number } | null = null;
      for (const p of this.#ports) {
        // Not into what the node it reads itself reads: that would be a circle.
        if (p.out || !p.free || p.type !== out.type || (reading && reads(live.doc, reading, p.node))) continue;
        const far = Math.hypot(here.x - p.x, (here.y - p.y) * 1.6);
        if (p.x > here.x + 8 && far < reach && (!best || far < best.far)) best = { p, far };
      }
      if (best) { wires.push({ from: ME, out: out.id, to: best.p.node, port: best.p.port }); ghosts.push({ from: here, to: { x: best.p.x, y: best.p.y }, hue: HUE[out.type] }); }
    }
    return { wires, ghosts };
  }

  #up() {
    if (this.phase === 'pressed') return this.#finish();
    if (this.phase !== 'held') return;
    if (!this.over) return this.cancel();
    const flow = this.flow!;
    const target = this.target;
    clearTimeout(this.#rest);
    let end: Point | undefined;
    if (target?.kind === 'wire') {
      // It goes where the graph showed it.
      if (live.hand?.kind !== 'insert') { const w = this.kept().get(target.id); if (w) live.into(w, this.#offered ?? flow.screenToFlowPosition(this.#hand)); }
      if (live.hand?.kind !== 'insert') return this.cancel();
      end = live.hand.node ? live.places[live.hand.node] : undefined;
      live.keep();
    } else {
      const at = this.#place();
      const hand = live.beside(this.kind!, at, target?.wires ?? []);
      if (!hand) return this.cancel();
      live.propose(hand);
      live.keep();
      end = at;
    }
    live.setDown();
    const to = end ? flow.flowToScreenPosition(end) : this.#at;
    this.#let();
    this.phase = 'settling';
    this.target = null;
    this.guides = [];
    this.ghosts = [];
    // The node is in the graph already: what the hand held goes to it and gives way.
    void this.#flyTo(`translate3d(${to.x}px, ${to.y}px, 0) scale(${this.zoom})`, 130, 0);
  }

  cancel() {
    if (this.phase === 'pressed') return this.#finish();
    if (this.phase !== 'held') return;
    const row = this.#tile?.getBoundingClientRect();
    this.#let();
    this.phase = 'returning';
    this.#clear();
    live.drop('insert');
    live.setDown();
    const small = row ? row.width / WIDTH : this.zoom;
    void this.#flyTo(row ? `translate3d(${row.left}px, ${row.top}px, 0) scale(${small})` : (this.element?.style.transform ?? ''), 150, 0);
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
    clearTimeout(this.#rest);
    document.body.style.cursor = '';
    if (this.#tile?.hasPointerCapture(this.#pointer)) this.#tile.releasePointerCapture(this.#pointer);
    this.over = false;
  }
  #finish() {
    if (this.#stop) this.#let();
    this.target = null;
    this.guides = [];
    this.ghosts = [];
    this.#rested = null;
    this.#offered = null;
    this.shown = false;
    this.phase = 'idle';
    this.kind = null;
    this.#fly = null;
  }
}
export const carry = new Carry();
