// What letting go of a node here would do: which lines it stands on, which
// connection it goes into, which ports it meets. Only places and distances;
// what fits where was said by the backend (`InsertionOffer`).
import type { Between } from '$lib/bindings/Between';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import type { PortRef } from '$lib/bindings/PortRef';

export interface P {
  x: number;
  y: number;
}
/** A node of the graph. Ports from its corner, as they are drawn. */
export interface Spot extends P {
  id: string;
  w: number;
  h: number;
  ins: ReadonlyMap<string, P>;
  outs: ReadonlyMap<string, P>;
  /** Inputs that have to be given something and have nothing. */
  open: ReadonlySet<string>;
}
/** The node in the hand. */
export type Face = Omit<Spot, 'id' | 'open' | 'x' | 'y'>;
/** A connection as points of the graph. */
export interface Path {
  id: string;
  from: string;
  to: string;
  points: readonly P[];
}
export interface Guide {
  axis: 'x' | 'y';
  at: number;
  from: number;
  to: number;
}
export interface Wire {
  from: P;
  to: P;
  /** The output it starts from; its type gives the colour. */
  source: PortRef;
}
export interface Link {
  from: PortRef;
  to: PortRef;
}
export interface Room {
  ids: ReadonlySet<string>;
  by: number;
}
export interface Proposal {
  /** `wire`: into a connection. `near`: to ports beside it. `free`: only there. */
  kind: 'wire' | 'near' | 'free';
  place: P;
  guides: Guide[];
  wires: Wire[];
  links: Link[];
  /** The connection that opens. */
  edge: string | null;
  room: Room;
}

const MAGNET = 7; // pixels from a line at which it holds, and to let go of it
const HOLD = 11;
const WIRE = 20; // pixels from a connection at which it opens
const REACH = 170; // pixels from port to port
export const GAP = 74; // between two columns
/** An optional input is meant only when one is very close to it. */
const OPTIONAL = 3;
export const HEAD = 34;
export const NO_ROOM: Room = { ids: new Set(), by: 0 };

export const add = (a: P, b: P): P => ({ x: a.x + b.x, y: a.y + b.y });
export const edgeOf = (to: PortRef) => `${to.node}:${to.port}`;

/** The edges of the nodes around it, held a little longer than they catch. */
export function guidesAt(raw: P, face: Face, spots: readonly Spot[], was: readonly Guide[], pixel: number): { at: P; guides: Guide[] } {
  const around = spots.filter((n) => Math.abs(n.x - raw.x) < 1100 && Math.abs(n.y - raw.y) < 700);
  const at = { ...raw };
  for (const axis of ['x', 'y'] as const) {
    let best = (was.some((g) => g.axis === axis) ? HOLD : MAGNET) * pixel;
    for (const n of around) {
      const far = Math.abs(n[axis] - raw[axis]);
      if (far < best) [best, at[axis]] = [far, n[axis]];
    }
  }
  const guides: Guide[] = [];
  const on = (axis: 'x' | 'y') => around.filter((n) => Math.abs(n[axis] - at[axis]) < 0.5);
  const column = on('x');
  if (column.length > 0 && Math.abs(at.x - raw.x) <= HOLD * pixel) {
    guides.push({ axis: 'x', at: at.x, from: Math.min(at.y, ...column.map((n) => n.y)) - 12, to: Math.max(at.y + face.h, ...column.map((n) => n.y + n.h)) + 12 });
  }
  const row = on('y');
  if (row.length > 0 && Math.abs(at.y - raw.y) <= HOLD * pixel) {
    guides.push({ axis: 'y', at: at.y, from: Math.min(at.x, ...row.map((n) => n.x)) - 12, to: Math.max(at.x + face.w, ...row.map((n) => n.x + n.w)) + 12 });
  }
  return { at, guides };
}

/** The connection under the hand or under the head of the node, if it fits into one. */
export function wireUnder(raw: P, hand: P, face: Face, offer: InsertionOffer, spots: readonly Spot[], paths: readonly Path[], was: Proposal | null, pixel: number): Proposal | null {
  const fitting = new Map(offer.connections.map((c) => [edgeOf(c.to), c]));
  const head = { x: raw.x + face.w / 2, y: raw.y + HEAD / 2 };
  const opened = was?.kind === 'wire' ? was.edge : null;
  const room = was?.room ?? NO_ROOM;
  let best: { between: Between; id: string; far: number } | null = null;
  for (const path of paths) {
    const between = fitting.get(path.id);
    if (!between) continue;
    const reach = (path.id === opened ? WIRE * 1.8 : WIRE) * pixel;
    const shift = room.ids.has(path.to) && path.id !== opened ? room.by : 0;
    for (const p of path.points) {
      const far = Math.min(Math.hypot(p.x + shift - head.x, p.y - head.y), Math.hypot(p.x + shift - hand.x, p.y - hand.y));
      if (far < reach && (!best || far < best.far)) best = { between, id: path.id, far };
    }
  }
  if (!best) return null;
  const { between, id } = best;
  const [from, to] = [spots.find((n) => n.id === between.from.node), spots.find((n) => n.id === between.to.node)];
  const [gives, takes] = [from?.outs.get(between.from.port), to?.ins.get(between.to.port)];
  const [into, out] = [face.ins.get(between.input), face.outs.get(between.output)];
  if (!from || !to || !gives || !takes || !into || !out) return null;
  const [a, b] = [add(from, gives), add(to, takes)];
  const by = Math.max(0, Math.round(2 * GAP + face.w - (b.x - a.x)));
  // On a long connection it lies where the hand is, beside what is there already.
  const x = by > 0 ? a.x + GAP : Math.min(b.x - GAP - face.w, Math.max(a.x + GAP, raw.x));
  const along = Math.min(1, Math.max(0, (x + face.w / 2 - a.x) / Math.max(1, b.x - a.x)));
  const wish = a.y + (b.y - a.y) * (3 * along ** 2 - 2 * along ** 3) - (into.y + out.y) / 2;
  const taken = (y: number) => by === 0 && spots.some((n) => n.x < x + face.w + 12 && n.x + n.w + 12 > x && n.y < y + face.h + 12 && n.y + n.h + 12 > y);
  let y = wish;
  for (let far = 0; far < 900 && taken(y); far += 8) y = [wish - far, wish + far].find((v) => !taken(v)) ?? y;
  const place = { x: Math.round(x), y: Math.round(y) };
  const me = { input: { node: offer.node, port: between.input }, output: { node: offer.node, port: between.output } };
  return {
    kind: 'wire',
    place,
    guides: [],
    edge: id,
    room: by > 0 ? { ids: after(to.id, from.x, spots, paths), by } : NO_ROOM,
    wires: [
      { from: a, to: add(place, into), source: between.from },
      { from: add(place, out), to: { x: b.x + by, y: b.y }, source: me.output },
    ],
    links: [
      { from: between.from, to: me.input },
      { from: me.output, to: between.to },
    ],
  };
}

/** The node and everything it goes on to, to the right of `left`: what moves when room is made. */
function after(first: string, left: number, spots: readonly Spot[], paths: readonly Path[]): Set<string> {
  const x = new Map(spots.map((n) => [n.id, n.x]));
  const next = new Map<string, string[]>();
  for (const { from, to } of paths) next.set(from, [...(next.get(from) ?? []), to]);
  const all = new Set<string>();
  const waiting = [first];
  for (let id = waiting.pop(); id !== undefined; id = waiting.pop()) {
    if (all.has(id)) continue;
    all.add(id);
    for (const to of next.get(id) ?? []) if ((x.get(to) ?? -Infinity) > left) waiting.push(to);
  }
  return all;
}

/** A free port it belongs to, close by: to its left for an input, to its right for an output. */
export function near(at: P, face: Face, offer: InsertionOffer, spots: readonly Spot[], pixel: number): { links: Link[]; wires: Wire[] } {
  const by = new Map(spots.map((n) => [n.id, n]));
  const needed = new Set(offer.definition.inputs.filter((i) => i.default === null).map((i) => i.id));
  const links: Link[] = [];
  const wires: Wire[] = [];
  type Pair = { link: Link; wire: Wire; far: number };
  const nearest = (ports: InsertionOffer['inputs'], mine: ReadonlyMap<string, P>, side: 'in' | 'out') => {
    let best: Pair | null = null;
    for (const [port, others] of Object.entries(ports)) {
      const offset = mine.get(port);
      if (!offset || !others) continue;
      const here = add(at, offset);
      for (const other of others) {
        const node = by.get(other.node);
        const there = (side === 'in' ? node?.outs : node?.ins)?.get(other.port);
        if (!node || !there) continue;
        const point = add(node, there);
        const ahead = side === 'in' ? here.x - point.x : point.x - here.x;
        const meant = side === 'in' ? needed.has(port) : node.open.has(other.port);
        const far = Math.hypot(here.x - point.x, (here.y - point.y) * 1.6) * (meant ? 1 : OPTIONAL);
        if (ahead <= 8 || far >= REACH * pixel || (best && far >= best.far)) continue;
        const self = { node: offer.node, port };
        best = side === 'in' ? { link: { from: other, to: self }, wire: { from: point, to: here, source: other }, far } : { link: { from: self, to: other }, wire: { from: here, to: point, source: self }, far };
      }
    }
    return best as Pair | null;
  };
  for (const found of [nearest(offer.inputs, face.ins, 'in'), nearest(offer.outputs, face.outs, 'out')]) {
    if (!found) continue;
    links.push(found.link);
    wires.push(found.wire);
  }
  return { links, wires };
}

/** Everything a drop here would do. */
export function propose(raw: P, hand: P, face: Face, offer: InsertionOffer | null, spots: readonly Spot[], paths: readonly Path[], was: Proposal | null, pixel: number): Proposal {
  const into = offer && wireUnder(raw, hand, face, offer, spots, paths, was, pixel);
  if (into) return into;
  const { at, guides } = guidesAt(raw, face, spots, was?.guides ?? [], pixel);
  const { links, wires } = offer ? near(at, face, offer, spots, pixel) : { links: [], wires: [] };
  return { kind: links.length > 0 ? 'near' : 'free', place: at, guides, wires, links, edge: null, room: NO_ROOM };
}

/** Where to put a node without a hand: after `from`, beside what is there already. */
export function freePlace(wish: P, size: { w: number; h: number }, spots: readonly Spot[]): P {
  const taken = (y: number) => spots.some((n) => n.x < wish.x + size.w + 12 && n.x + n.w + 12 > wish.x && n.y < y + size.h + 12 && n.y + n.h + 12 > y);
  for (let far = 0; far < 2000; far += 16) for (const y of [wish.y + far, wish.y - far]) if (!taken(y)) return { x: Math.round(wish.x), y: Math.round(y) };
  return { x: Math.round(wish.x), y: Math.round(wish.y) };
}
