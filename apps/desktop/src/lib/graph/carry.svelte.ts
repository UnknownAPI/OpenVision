// Carrying something from where it is to where it is wanted: a node from the
// library to a graph, a file to a property, a sample to the debugger, a result
// to a viewer. One gesture for all of them; a place says what it would do.
//
// Pointer events, not the browser's drag and drop, which shows a picture of its
// own and says nothing of where it is. What follows the hand is one element
// whose transform is written in the pointer event itself: no reactive state, no
// easing, nothing else drawn anew. What a drop would do is found once per
// picture and only drawn. The graph is not changed before the hand lets go, and
// then by one command that one undo takes back.
import type { useSvelteFlow } from '@xyflow/svelte';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import { toBackendError } from '$lib/backend/api';
import { glide, still } from '$lib/shell/motion';
import type { AppModel } from '$lib/state/app.svelte';
import { connection, hold } from './connection.svelte';
import { addCommand, becomesNode, type Item } from './item';
import { GAP, HEAD, NO_ROOM, freePlace, propose, type Face, type P, type Path, type Proposal, type Spot } from './propose';

type Flow = ReturnType<typeof useSvelteFlow>;
/** A graph in the window that a node can be put on. */
export interface Surface {
  model: AppModel;
  flow: Flow;
  element: HTMLElement;
  /** Work goes on there. */
  enter: () => void;
  /** Puts its nodes in order, as one step. */
  tidy?: () => Promise<void>;
}
/** How something is held over a place. */
export interface At {
  /** Ctrl: a copy instead of a reference, where a place knows both. */
  copy: boolean;
  /** Across the place, 0 to 1. */
  x: number;
}
/** Anything else it can be put on. */
export interface Place {
  /** What letting go would do, in words; null: nothing, this is not taken here. */
  does: (item: Item, at: At) => string | null;
  take: (item: Item, at: At) => Promise<boolean>;
  /** Opens when something is held over it for a moment, and the hand goes on from there. */
  opens?: (item: Item) => void;
}
export type Phase = 'idle' | 'pressed' | 'held' | 'settling' | 'returning';

const START = 4; // pixels before a press is a drag
const EDGE = 44; // pixels from the edge at which the canvas comes along
const OPENS = 450; // ms over a place until it opens
const STAY = 180; // ms there before it does: a hand on its way out moves nothing
export const WIDTH = 224;
const EASE = 'cubic-bezier(0.2, 0.7, 0.2, 1)';

class Carry {
  phase = $state<Phase>('idle');
  item = $state.raw<Item | null>(null);
  /** The graph the hand is over. */
  over = $state.raw<Surface | null>(null);
  /** The place the hand is over, if it takes this, and what it would do. */
  place = $state.raw<Place | null>(null);
  does = $state<string | null>(null);
  copy = $state(false);
  /** Of a value in the hand: the inputs its connection may go to. */
  known = $state.raw<ReadonlySet<string> | null>(null);
  /** A file is looked at by the service before it is used. */
  checking = $state(false);
  /** Where in the node the hand holds it, in the node's own pixels. */
  grip = $state(0);
  /** The last press became a drag: the click that follows it means nothing. */
  moved = false;
  /** It was over one since it was taken. */
  been = $state(false);
  /** What that graph has for the node; `null` until the backend said it. */
  offer = $state.raw<InsertionOffer | null>(null);
  /** Why it cannot be put there. */
  refused = $state<string | null>(null);
  proposal = $state.raw<Proposal | null>(null);
  /** Put down and added, but still drawn by the hand until that has arrived. */
  arriving = $state.raw<{ model: AppModel; node: string } | null>(null);
  zoom = $state(1);

  /** Written by `CarryLayer`: what is moved, and the node in it. */
  element: HTMLElement | null = null;
  inner: HTMLElement | null = null;

  #surfaces = new Set<Surface>();
  #places = new Map<Element, Place>();
  #at: At = { copy: false, x: 0 };
  #over: { place: Place; since: number } | null = null;
  /** What makes the node read the file in the hand, for a node `''`. */
  #bindings: Promise<EditCommand[]> | null = null;
  #tile: HTMLElement | null = null;
  #down: P = { x: 0, y: 0 };
  #hand: P = { x: 0, y: 0 };
  #hold: P = { x: 0, y: 0 }; // what the hand holds, in the node's own pixels
  #offset: P = { x: 0, y: 0 }; // what a line adds, in pixels of the window
  #shown: P = { x: 0, y: 0 };
  #free = false;
  #armed = false;
  #stayed = 0;
  #frame = 0;
  #last = 0;
  #pointer = 0;
  #spots: Spot[] = [];
  #paths: Path[] = [];
  #face: Face | null = null;
  #view = '';
  #measured = 0;
  #asked: AppModel | null = null;
  #fly: Animation | null = null;
  #stop: AbortController | null = null;

  register(surface: Surface): () => void {
    this.#surfaces.add(surface);
    return () => {
      this.#surfaces.delete(surface);
      if (this.over === surface) this.over = null;
    };
  }

  surfaceOf(model: AppModel): Surface | null {
    return [...this.#surfaces].find((s) => s.model === model) ?? null;
  }

  /** For an element: something can be put on it. It is marked `data-takes` then, and `data-here` under the hand. */
  readonly takes = (element: HTMLElement, place: Place | null) => {
    let now = $state.raw(place);
    const set = (next: Place | null) => {
      now = next;
      if (next) this.#places.set(element, next);
      else this.#places.delete(element);
    };
    set(place);
    $effect(() => {
      element.toggleAttribute('data-takes', this.phase === 'held' && this.fits(now));
      element.toggleAttribute('data-here', now !== null && this.place === now);
    });
    return { update: set, destroy: () => void this.#places.delete(element) };
  };

  /** Whether a place takes what is in the hand: it is marked then. */
  fits(place: Place | null): boolean {
    const { item, known, copy } = this;
    void known;
    return place !== null && item !== null && this.phase === 'held' && this.refused === null && place.does(item, { copy, x: 0.5 }) !== null;
  }

  press(event: PointerEvent, item: Item, model: AppModel): void {
    if (event.button !== 0 || this.phase === 'held') return;
    const tile = event.currentTarget as HTMLElement;
    // A control inside what can be dragged keeps its own press: capturing the
    // pointer would send the click to the tile, and the control would be dead.
    const control = (event.target as Element | null)?.closest('button:not([tabindex="-1"]), a, input, select, textarea, [role="combobox"]');
    if (control && control !== tile && tile.contains(control)) return;
    this.#fly?.cancel();
    this.#finish();
    tile.setPointerCapture(event.pointerId);
    this.#tile = tile;
    this.#pointer = event.pointerId;
    this.#down = this.#hand = { x: event.clientX, y: event.clientY };
    this.#free = event.altKey;
    this.#at = { copy: event.ctrlKey, x: 0 };
    this.copy = event.ctrlKey;
    this.item = item;
    this.phase = 'pressed';
    this.moved = false;
    // Asked now, the answer is there when the hand moves.
    void this.#ask(model);
    void item.value?.fits.then((fits) => this.item === item && (this.known = fits));
    this.#stop = new AbortController();
    const on = { signal: this.#stop.signal };
    // On the window: a studio may close under the hand, and the row with it.
    window.addEventListener('pointermove', (e) => this.#move(e), { ...on, capture: true });
    window.addEventListener('pointerup', (e) => e.pointerId === this.#pointer && this.#up(), { ...on, capture: true });
    window.addEventListener('pointercancel', (e) => e.pointerId === this.#pointer && this.cancel(), { ...on, capture: true });
    tile.addEventListener('lostpointercapture', () => tile.isConnected && this.cancel(), on);
    window.addEventListener('blur', () => this.cancel(), on);
    window.addEventListener(
      'keydown',
      (e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          e.stopPropagation();
          this.cancel();
        }
        if (e.key === 'Alt') {
          e.preventDefault();
          this.#free = true;
        }
        if (e.key === 'Control') this.copy = true;
      },
      { ...on, capture: true },
    );
    const up = (e: KeyboardEvent) => {
      if (e.key === 'Alt') this.#free = false;
      if (e.key === 'Control') this.copy = false;
    };
    window.addEventListener('keyup', up, { ...on, capture: true });
  }

  /** What `model`'s graph has for the node in the hand. */
  async #ask(model: AppModel): Promise<void> {
    const { item } = this;
    if (!item || this.#asked === model || !becomesNode(item)) return;
    this.#asked = model;
    this.offer = null;
    this.refused = null;
    if (item.reader) void this.#check(item, model);
    try {
      const offer = await model.backend.insertionOffer(model.scoped(addCommand(item, null, null, model.scope)));
      if (this.#asked !== model || this.item !== item) return;
      this.offer = offer;
      if (this.over?.model === model) hold(model, offer);
    } catch (error) {
      if (this.#asked === model && this.item === item) this.refused = toBackendError(error).message;
    }
  }

  /** Whether the file is what its name says: before it is put anywhere. */
  async #check(item: Item, model: AppModel): Promise<void> {
    const asked = model.fileBindings('', item.reader!, item.id);
    this.#bindings = asked;
    this.checking = true;
    try {
      await asked;
    } catch (error) {
      if (this.#bindings === asked) this.refused = toBackendError(error).message;
    } finally {
      if (this.#bindings === asked) this.checking = false;
    }
  }

  #move(event: PointerEvent): void {
    if (event.pointerId !== this.#pointer) return;
    this.#hand = { x: event.clientX, y: event.clientY };
    this.#free = event.altKey;
    if (this.copy !== event.ctrlKey) this.copy = event.ctrlKey;
    if (this.phase === 'pressed' && Math.hypot(this.#hand.x - this.#down.x, this.#hand.y - this.#down.y) > START) this.#pickUp();
    if (this.phase === 'held') this.#draw();
  }

  #pickUp(): void {
    const row = this.#tile!.getBoundingClientRect();
    const first = [...this.#surfaces].find((s) => s.model === this.#asked) ?? [...this.#surfaces][0];
    this.zoom = first?.flow.getZoom() ?? 1;
    // The hand keeps the place it took the row by.
    this.#hold = { x: Math.min(WIDTH - 12, Math.max(12, ((this.#down.x - row.left) / Math.max(1, row.width)) * WIDTH)), y: HEAD / 2 };
    this.grip = this.#hold.x;
    this.moved = true;
    this.#offset = { x: 0, y: 0 };
    this.#armed = false;
    this.#face = null;
    this.been = false;
    this.phase = 'held';
    document.documentElement.classList.add('ov-carrying');
    this.#last = performance.now();
    this.#frame = requestAnimationFrame(this.#tick);
    queueMicrotask(() => {
      this.#draw();
      if (still() || !this.inner) return;
      // The row becomes the head of the node, the rest unrolls below it.
      const high = this.inner.offsetHeight;
      this.inner.style.transformOrigin = `${this.#hold.x}px ${this.#hold.y}px`;
      this.inner.animate(
        [
          { transform: `scale(${row.width / (WIDTH * this.zoom)})`, clipPath: `inset(0 0 ${Math.max(0, high - HEAD)}px 0 round 8px)`, opacity: 0.6 },
          { transform: 'none', clipPath: 'inset(-40px -40px -60px -40px round 8px)', opacity: 1 },
        ],
        { duration: 110, easing: EASE },
      );
    });
  }

  /** The only thing done for every movement. */
  #draw(): void {
    this.#shown = { x: this.#hand.x - this.#hold.x * this.zoom + this.#offset.x, y: this.#hand.y - this.#hold.y * this.zoom + this.#offset.y };
    if (this.element) this.element.style.transform = `translate3d(${this.#shown.x}px, ${this.#shown.y}px, 0) scale(${this.zoom})`;
  }

  #tick = (now: number): void => {
    if (this.phase !== 'held') return;
    const passed = Math.min(50, now - this.#last);
    this.#last = now;
    const { x, y } = this.#hand;
    let box = new DOMRect();
    const node = this.item !== null && becomesNode(this.item);
    const over = [...this.#surfaces].find((surface) => {
      if (!node) return false;
      const r = surface.element.getBoundingClientRect();
      const inside = x > r.left && x < r.right && y > r.top && y < r.bottom;
      if (inside) box = r;
      return inside;
    });
    if ((over ?? null) !== this.over) this.#enter(over ?? null);
    const place = over ? null : this.#placeAt(x, y, now);
    if (place !== this.place) this.place = place;
    if (place) this.been = true;
    let want = { x: 0, y: 0 };
    if (over) {
      this.#pan(over, box, passed);
      const zoom = over.flow.getZoom();
      if (zoom !== this.zoom) {
        this.zoom = zoom;
        this.#draw();
      }
      want = this.#propose(over, now);
    }
    // A line takes hold within three or four pictures. The hand itself is never slowed.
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

  /** The innermost place that is seen there and takes it. */
  #placeAt(x: number, y: number, now: number): Place | null {
    const { item } = this;
    let found: Place | null = null;
    let says: string | null = null;
    for (let at = document.elementFromPoint?.(x, y) ?? null; at && item && !found; at = at.parentElement) {
      const place = this.#places.get(at);
      if (!place) continue;
      const box = at.getBoundingClientRect();
      const held = { copy: this.copy, x: box.width > 0 ? (x - box.left) / box.width : 0.5 };
      says = this.refused === null ? place.does(item, held) : null;
      if (says !== null) [found, this.#at] = [place, held];
    }
    if (this.does !== says) this.does = says;
    if (this.#over?.place !== found) this.#over = found && { place: found, since: now };
    else if (this.#over && found?.opens && now - this.#over.since > OPENS) {
      this.#over = null;
      found.opens(item!);
    }
    return found;
  }

  #enter(surface: Surface | null): void {
    this.over = surface;
    this.#stayed = 0;
    this.proposal = null;
    hold(null);
    this.#view = '';
    if (!surface) return;
    this.been = true;
    // Another workflow has something else for it.
    if (this.#asked !== surface.model) void this.#ask(surface.model);
    else if (this.offer) hold(surface.model, this.offer);
  }

  /** Near the edge the canvas comes along, once the hand has been further in. */
  #pan({ flow }: Surface, box: DOMRect, passed: number): void {
    const { x, y } = this.#hand;
    const into = (low: number, high: number, v: number) => (v < low + EDGE ? (low + EDGE - v) / EDGE : v > high - EDGE ? -(v - high + EDGE) / EDGE : 0);
    const by = { x: into(box.left, box.right, x), y: into(box.top, box.bottom, y) };
    if (by.x === 0 && by.y === 0) this.#armed = true;
    this.#stayed = by.x === 0 && by.y === 0 ? 0 : this.#stayed + passed;
    if (!this.#armed || this.#stayed < STAY) return;
    const v = flow.getViewport();
    void flow.setViewport({ ...v, x: v.x + by.x * Math.abs(by.x) * passed * 0.9, y: v.y + by.y * Math.abs(by.y) * passed * 0.9 });
  }

  /** The nodes and connections as they lie, taken when the hand comes in and after the canvas moved. */
  #measure({ model, flow, element }: Surface, now: number): void {
    const { x, y, zoom } = flow.getViewport();
    const view = `${x} ${y} ${zoom} ${model.doc?.revision}`;
    // While nodes make room the connections are not where they belong.
    if (view === this.#view || now - this.#measured < 120 || this.proposal?.kind === 'wire') return;
    this.#view = view;
    this.#measured = now;
    this.#spots = spotsOf(model, flow);
    this.#paths = model.graph.edges.map((edge) => {
      const path = element.querySelector<SVGPathElement>(`.svelte-flow__edge[data-id="${CSS.escape(edge.id)}"] .svelte-flow__edge-path`);
      const long = path?.getTotalLength?.() ?? 0;
      const n = Math.ceil(long / 14);
      const points = path && n > 0 ? Array.from({ length: n + 1 }, (_, i) => path.getPointAtLength((long * i) / n)).map((p) => ({ x: p.x, y: p.y })) : [];
      return { id: edge.id, from: edge.source, to: edge.target, points };
    });
  }

  /** What a drop here would do. Returns what a line moves it by, in pixels. */
  #propose(surface: Surface, now: number): P {
    this.#measure(surface, now);
    this.#face ??= this.#look();
    const none = { x: 0, y: 0 };
    if (!this.#face) return none;
    const raw = surface.flow.screenToFlowPosition({ x: this.#hand.x - this.#hold.x * this.zoom, y: this.#hand.y - this.#hold.y * this.zoom });
    if (this.#free || this.refused) {
      this.proposal = null;
      return none;
    }
    const hand = surface.flow.screenToFlowPosition(this.#hand);
    const next = propose(raw, hand, this.#face, this.offer, this.#spots, this.#paths, this.proposal, 1 / this.zoom);
    if (!same(next, this.proposal)) this.proposal = next;
    if (next.kind === 'wire') return none;
    return { x: (next.place.x - raw.x) * this.zoom, y: (next.place.y - raw.y) * this.zoom };
  }

  /** The node in the hand as it is drawn: its size and where its ports are. */
  #look(): Face | null {
    if (!this.inner || !this.offer) return null;
    const { inner } = this;
    const ports = (side: string) =>
      new Map(
        [...inner.querySelectorAll<HTMLElement>(`[data-held-port="${side}"]`)].map((dot) => {
          let [x, y] = [dot.offsetWidth / 2, dot.offsetHeight / 2];
          for (let at: HTMLElement | null = dot; at && at !== inner; at = at.offsetParent as HTMLElement | null) [x, y] = [x + at.offsetLeft, y + at.offsetTop];
          return [dot.dataset.port!, { x: side === 'in' ? 0 : inner.offsetWidth, y }];
        }),
      );
    return { w: inner.offsetWidth, h: inner.offsetHeight, ins: ports('in'), outs: ports('out') };
  }

  #up(): void {
    if (this.phase === 'pressed') return this.#finish();
    if (this.phase !== 'held') return;
    const { over, item, proposal, offer, place } = this;
    if (place && item && !this.refused) return void this.#fill(place, item);
    if (!over || !item || this.refused) return this.cancel();
    const bindings = this.#bindings;
    const raw = over.flow.screenToFlowPosition({ x: this.#hand.x - this.#hold.x * this.zoom, y: this.#hand.y - this.#hold.y * this.zoom });
    // A line holds exactly, whatever was still to go.
    const wish = proposal?.place ?? raw;
    const at = { x: Math.round(wish.x), y: Math.round(wish.y) };
    const room = proposal?.room ?? NO_ROOM;
    const places = new Map(this.#spots.map((n) => [n.id, n]));
    const moves = Object.fromEntries([...room.ids].flatMap((id) => (places.has(id) ? [[id, { x: places.get(id)!.x + room.by, y: places.get(id)!.y }]] : [])));
    const commands: EditCommand[] = [addCommand(item, offer?.node ?? null, at, over.model.scope)];
    for (const { from, to } of proposal?.links ?? []) commands.push({ op: 'connect', from_node: from.node, from_port: from.port, to_node: to.node, to_port: to.port });
    this.#let();
    over.enter();
    hold(null);
    this.phase = 'settling';
    if (offer) this.arriving = { model: over.model, node: offer.node };
    const end = over.flow.flowToScreenPosition(at);
    const flown = this.#flyTo(`translate3d(${end.x}px, ${end.y}px, 0) scale(${this.zoom})`, 130, 1);
    const putting = item.reader ? this.#reading(over.model, bindings, commands, offer?.node ?? null, moves) : over.model.place(commands, offer?.node ?? null, moves);
    void putting.then(async (added) => {
      await flown;
      if (this.phase !== 'settling' || this.item !== item) return;
      // It was refused, and the message says why: it goes back where it came from.
      if (added) {
        if (item.kind === 'node') over.model.bench.library.used(item.id);
        this.#finish();
      }
      else await this.#back();
    });
  }

  /** Puts down a node with the file it reads, once the service has looked at that. */
  async #reading(model: AppModel, bindings: Promise<EditCommand[]> | null, commands: EditCommand[], node: string | null, moves: Record<string, P>): Promise<boolean> {
    const set = await bindings?.catch(() => null);
    if (!set || node === null) return false;
    return model.place([...commands, ...set.map((command) => (command.op === 'set_binding' ? { ...command, node } : command))], node, moves);
  }

  /** Puts it on the place, which does with it what it said. */
  async #fill(place: Place, item: Item): Promise<void> {
    this.#let();
    this.phase = 'settling';
    const flown = this.#flyTo(this.element?.style.transform ?? 'none', 100, 0);
    const read = await place.take(item, this.#at);
    await flown;
    if (this.phase !== 'settling' || this.item !== item) return;
    if (read) this.#finish();
    else await this.#back();
  }

  /**
   * Adds `item` without a hand: after the node that is chosen and connected to
   * it where the backend says it fits, or in the middle of what is seen.
   */
  async add(item: Item, model: AppModel): Promise<boolean> {
    const surface = [...this.#surfaces].find((s) => s.model === model);
    if (item.reader) {
      const node = (await model.backend.insertionOffer(model.scoped(addCommand(item, null, null, model.scope))).catch(() => null))?.node;
      if (node === undefined) return false;
      let set: EditCommand[] = [];
      const checked = await model.attempt(async () => {
        set = await model.fileBindings(node, item.reader!, item.id);
      });
      return checked && model.place([addCommand(item, node, null, model.scope), ...set], node);
    }
    const asked = addCommand(item, null, null, model.scope);
    const offer = surface ? await model.backend.insertionOffer(model.scoped(asked)).catch(() => null) : null;
    // Without a graph to see, or refused: the backend places it, or says why not.
    if (!surface || !offer) {
      const added = await model.edit(asked);
      if (added && item.kind === 'node') model.bench.library.used(item.id);
      return added;
    }
    const { flow, element } = surface;
    const spots = spotsOf(model, flow);
    const from = spots.find((n) => n.id === model.selectedNode);
    const box = element.getBoundingClientRect();
    const size = { w: WIDTH, h: 60 + 20 * (offer.definition.inputs.length + offer.definition.outputs.length) };
    const middle = flow.screenToFlowPosition({ x: box.left + box.width / 2, y: box.top + box.height / 2 });
    const at = freePlace(from ? { x: from.x + from.w + GAP, y: from.y } : { x: middle.x - size.w / 2, y: middle.y - size.h / 2 }, size, spots);
    const commands = [addCommand(item, offer.node, at, model.scope)];
    const wanted = offer.definition.inputs.find((port) => port.default === null && offer.inputs[port.id]?.some((ref) => ref.node === from?.id));
    const output = wanted && offer.inputs[wanted.id]!.find((ref) => ref.node === from?.id);
    if (wanted && output) commands.push({ op: 'connect', from_node: output.node, from_port: output.port, to_node: offer.node, to_port: wanted.id });
    const added = await model.place(commands, offer.node);
    if (!added) return false;
    if (item.kind === 'node') model.bench.library.used(item.id);
    const corner = flow.flowToScreenPosition(at);
    const end = flow.flowToScreenPosition({ x: at.x + size.w, y: at.y + size.h });
    if (corner.x < box.left || corner.y < box.top || end.x > box.right || end.y > box.bottom) {
      void flow.setCenter(at.x + size.w / 2, at.y + size.h / 2, { zoom: flow.getZoom(), duration: glide(160) });
    }
    return true;
  }

  /** Lets go of it, wherever it is. Nothing changed. */
  cancel(): void {
    if (this.phase === 'pressed') return this.#finish();
    if (this.phase !== 'held') return;
    this.#let();
    void this.#back();
  }

  async #back(): Promise<void> {
    this.arriving = null;
    this.proposal = null;
    this.over = null;
    this.place = null;
    this.does = null;
    hold(null);
    this.phase = 'returning';
    const { item } = this;
    const row = this.#tile?.isConnected ? this.#tile.getBoundingClientRect() : null;
    const to = row && row.width > 0 ? `translate3d(${row.left}px, ${row.top}px, 0) scale(${row.width / WIDTH})` : (this.element?.style.transform ?? 'none');
    await this.#flyTo(to, 150, 0);
    if (this.phase === 'returning' && this.item === item) this.#finish();
  }

  /** The way there is for the eye: what was decided has happened already. */
  async #flyTo(transform: string, duration: number, opacity: number): Promise<void> {
    const { element } = this;
    if (!element || still()) return;
    const from = getComputedStyle(element).transform;
    this.#fly = element.animate([{ transform: from, opacity: 1 }, { transform, opacity }], { duration, easing: EASE, fill: 'forwards' });
    await this.#fly.finished.catch(() => undefined);
  }

  /** The hand is open. */
  #let(): void {
    this.#stop?.abort();
    this.#stop = null;
    cancelAnimationFrame(this.#frame);
    document.documentElement.classList.remove('ov-carrying');
    if (this.#tile?.hasPointerCapture?.(this.#pointer)) this.#tile.releasePointerCapture(this.#pointer);
  }

  #finish(): void {
    if (this.#stop) this.#let();
    if (connection.held) hold(null);
    this.proposal = null;
    this.over = null;
    this.place = null;
    this.does = null;
    this.known = null;
    this.#over = null;
    this.checking = false;
    this.#bindings = null;
    this.arriving = null;
    this.phase = 'idle';
    this.item = null;
    this.offer = null;
    this.refused = null;
    this.#asked = null;
    this.#fly = null;
    this.#spots = [];
    this.#paths = [];
  }
}

/** The nodes of the graph that is shown, with their ports as far as they are drawn. */
export function spotsOf(model: AppModel, flow: Flow): Spot[] {
  return model.graph.nodes.map((node) => {
    const drawn = flow.getInternalNode(node.id);
    const ports = (side: 'source' | 'target') =>
      new Map((drawn?.internals.handleBounds?.[side] ?? []).flatMap((h) => (h.id ? [[h.id, { x: side === 'target' ? 0 : (drawn?.measured.width ?? WIDTH), y: h.y + h.height / 2 }] as const] : [])));
    return {
      id: node.id,
      ...node.position,
      w: drawn?.measured.width ?? WIDTH,
      h: drawn?.measured.height ?? 80,
      ins: ports('target'),
      outs: ports('source'),
      open: new Set(node.data.inputs.filter((input) => input.kind === 'unbound').map((input) => input.id)),
    };
  });
}

const plain = (p: Proposal | null) => p && JSON.stringify([p.kind, p.kind === 'wire' ? p.place : 0, p.guides, p.wires, p.edge, p.room.by]);
/** Drawn the same: a node that only follows the hand changes nothing else. */
const same = (a: Proposal, b: Proposal | null): boolean => {
  if (plain(a) !== plain(b)) return false;
  if (b) b.place = a.place;
  return true;
};

export const carry = new Carry();
