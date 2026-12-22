// What the page computes for the live graph. Small stand-ins for ten nodes,
// written here so that a value in the hand can be answered in the page: none
// of this is OpenVision's code, and no number it gives is OpenVision's. In the
// application `Session::preview` answers; `Cache` stands for the results the
// engine uses again.

export interface Img { w: number; h: number; data: Uint8Array }
export interface Blob { x0: number; y0: number; x1: number; y1: number; area: number }
/** A class is the name of an outcome, as the dataset has them. */
export type Value = Img | Blob[] | number | boolean | string;
export type Type = 'image' | 'blobs' | 'int' | 'bool' | 'class';
/** A check of an outcome: when what it reads is this, the part is of that class. */
export interface Rule { port: string; when: boolean; cls: string }
export interface Port { id: string; name: string; type: Type; default?: number | boolean; min?: number; max?: number; step?: number; unit?: string; /** Reads nothing without being incomplete. */ optional?: boolean; rule?: Rule }
export interface Kind {
  id: string;
  name: string;
  says: string;
  inputs: Port[];
  outputs: Port[];
  /** One of it is enough: it is not offered among the nodes to add. */
  only?: boolean;
  run(i: Record<string, Value>, n: NodeDoc): Record<string, Value>;
}

export const isImg = (v: Value | undefined): v is Img => typeof v === 'object' && v !== null && 'data' in v;
export const isBlobs = (v: Value | undefined): v is Blob[] => Array.isArray(v);

function blur(src: Img, r: number): Img {
  if (r <= 0) return src;
  const { w, h, data } = src;
  const n = 2 * r + 1;
  const tmp = new Uint8Array(w * h);
  const out = new Uint8Array(w * h);
  for (let y = 0; y < h; y++) {
    const row = y * w;
    let sum = 0;
    for (let i = -r; i <= r; i++) sum += data[row + Math.min(w - 1, Math.max(0, i))]!;
    for (let x = 0; x < w; x++) {
      tmp[row + x] = (sum / n + 0.5) | 0;
      sum += data[row + Math.min(w - 1, x + r + 1)]! - data[row + Math.max(0, x - r)]!;
    }
  }
  for (let x = 0; x < w; x++) {
    let sum = 0;
    for (let i = -r; i <= r; i++) sum += tmp[Math.min(h - 1, Math.max(0, i)) * w + x]!;
    for (let y = 0; y < h; y++) {
      out[y * w + x] = (sum / n + 0.5) | 0;
      sum += tmp[Math.min(h - 1, y + r + 1) * w + x]! - tmp[Math.max(0, y - r) * w + x]!;
    }
  }
  return { w, h, data: out };
}

function threshold(src: Img, level: number, dark: boolean): Img {
  const out = new Uint8Array(src.data.length);
  for (let i = 0; i < out.length; i++) out[i] = (dark ? src.data[i]! < level : src.data[i]! >= level) ? 255 : 0;
  return { w: src.w, h: src.h, data: out };
}

function mask(src: Img): Img {
  for (let i = 0; i < src.data.length; i++) if (src.data[i] !== 0 && src.data[i] !== 255) throw new Error('Expects a mask of 0 and 255; this image has grey values');
  return src;
}

/** One pass of a square of side 2r + 1 along rows, then along columns. Outside the picture counts as inside the thing. */
function pass(src: Uint8Array, w: number, h: number, r: number, erode: boolean): Uint8Array {
  const tmp = new Uint8Array(w * h);
  const out = new Uint8Array(w * h);
  for (let y = 0; y < h; y++) {
    const row = y * w;
    let ones = 0;
    for (let i = 0; i <= Math.min(r, w - 1); i++) if (src[row + i]) ones++;
    for (let x = 0; x < w; x++) {
      const len = Math.min(w - 1, x + r) - Math.max(0, x - r) + 1;
      tmp[row + x] = (erode ? ones === len : ones > 0) ? 255 : 0;
      if (x + r + 1 < w && src[row + x + r + 1]) ones++;
      if (x - r >= 0 && src[row + x - r]) ones--;
    }
  }
  for (let x = 0; x < w; x++) {
    let ones = 0;
    for (let i = 0; i <= Math.min(r, h - 1); i++) if (tmp[i * w + x]) ones++;
    for (let y = 0; y < h; y++) {
      const len = Math.min(h - 1, y + r) - Math.max(0, y - r) + 1;
      out[y * w + x] = (erode ? ones === len : ones > 0) ? 255 : 0;
      if (y + r + 1 < h && tmp[(y + r + 1) * w + x]) ones++;
      if (y - r >= 0 && tmp[(y - r) * w + x]) ones--;
    }
  }
  return out;
}

function open(src: Img, r: number): Img {
  if (r <= 0) return src;
  return { w: src.w, h: src.h, data: pass(pass(src.data, src.w, src.h, r, true), src.w, src.h, r, false) };
}

function findBlobs(src: Img, least: number, most: number): Blob[] {
  const { w, h, data } = src;
  const seen = new Uint8Array(w * h);
  const stack = new Int32Array(w * h);
  const found: Blob[] = [];
  for (let i = 0; i < w * h; i++) {
    if (!data[i] || seen[i]) continue;
    let top = 0;
    stack[top++] = i;
    seen[i] = 1;
    const b: Blob = { x0: w, y0: h, x1: 0, y1: 0, area: 0 };
    while (top > 0) {
      const p = stack[--top]!;
      const x = p % w;
      const y = (p - x) / w;
      b.area++;
      if (x < b.x0) b.x0 = x;
      if (x > b.x1) b.x1 = x;
      if (y < b.y0) b.y0 = y;
      if (y > b.y1) b.y1 = y;
      for (let dy = -1; dy <= 1; dy++) {
        const ny = y + dy;
        if (ny < 0 || ny >= h) continue;
        for (let dx = -1; dx <= 1; dx++) {
          const nx = x + dx;
          if (nx < 0 || nx >= w) continue;
          const q = ny * w + nx;
          if (data[q] && !seen[q]) { seen[q] = 1; stack[top++] = q; }
        }
      }
    }
    if (b.area >= least && b.area <= most) found.push(b);
  }
  return found.sort((a, b) => a.x0 - b.x0 || a.y0 - b.y0);
}

/** A picture at another size, each pixel the average of what it covers. */
function resize(src: Img, x0: number, y0: number, sw: number, sh: number, w: number, h: number): Img {
  const out = new Uint8Array(w * h);
  for (let y = 0; y < h; y++) {
    const [ya, yb] = [y0 + Math.floor((y * sh) / h), y0 + Math.max(Math.floor((y * sh) / h) + 1, Math.floor(((y + 1) * sh) / h))];
    for (let x = 0; x < w; x++) {
      const [xa, xb] = [x0 + Math.floor((x * sw) / w), x0 + Math.max(Math.floor((x * sw) / w) + 1, Math.floor(((x + 1) * sw) / w))];
      let sum = 0;
      for (let v = ya; v < yb; v++) for (let u = xa; u < xb; u++) sum += src.data[Math.min(src.h - 1, v) * src.w + Math.min(src.w - 1, u)]!;
      out[y * w + x] = (sum / ((yb - ya) * (xb - xa)) + 0.5) | 0;
    }
  }
  return { w, h, data: out };
}

/**
 * The part of a picture around the largest thing found, turned upright and
 * always at one size: what reads it sees the part, wherever and however it
 * lies. Which way it lies is taken from the bright pixels in its box.
 */
function cutOut(src: Img, around: Blob[]): Img {
  const b = around.reduce<Blob | undefined>((a, x) => (!a || x.area > a.area ? x : a), undefined);
  if (!b) throw new Error('Nothing was found to cut out');
  const seen = new Uint32Array(256);
  for (let y = b.y0; y <= b.y1; y++) for (let x = b.x0; x <= b.x1; x++) seen[src.data[y * src.w + x]!]!++;
  const all = (b.x1 - b.x0 + 1) * (b.y1 - b.y0 + 1);
  const at = (part: number) => { let n = 0; for (let v = 0; v < 256; v++) { n += seen[v]!; if (n >= all * part) return v; } return 255; };
  const level = (at(0.03) + at(0.97)) / 2;
  let [n, sx, sy] = [0, 0, 0];
  for (let y = b.y0; y <= b.y1; y++) for (let x = b.x0; x <= b.x1; x++) if (src.data[y * src.w + x]! >= level) { n++; sx += x; sy += y; }
  if (!n) throw new Error('Nothing bright was found to cut out');
  const [cx, cy] = [sx / n, sy / n];
  let [xx, yy, xy] = [0, 0, 0];
  for (let y = b.y0; y <= b.y1; y++) for (let x = b.x0; x <= b.x1; x++) if (src.data[y * src.w + x]! >= level) { xx += (x - cx) ** 2; yy += (y - cy) ** 2; xy += (x - cx) * (y - cy); }
  const turn = 0.5 * Math.atan2(2 * xy, xx - yy);
  const [c, sn] = [Math.cos(turn), Math.sin(turn)];
  // How far it reaches along its own two directions.
  let [u0, u1, v0, v1] = [0, 0, 0, 0];
  for (let y = b.y0; y <= b.y1; y++) for (let x = b.x0; x <= b.x1; x++) if (src.data[y * src.w + x]! >= level) {
    const [u, v] = [(x - cx) * c + (y - cy) * sn, (y - cy) * c - (x - cx) * sn];
    if (u < u0) u0 = u; if (u > u1) u1 = u; if (v < v0) v0 = v; if (v > v1) v1 = v;
  }
  const [w, h] = [192, 128];
  const out = new Uint8Array(w * h);
  for (let j = 0; j < h; j++) for (let i = 0; i < w; i++) {
    const [u, v] = [u0 + ((i + 0.5) / w) * (u1 - u0), v0 + ((j + 0.5) / h) * (v1 - v0)];
    const [x, y] = [cx + u * c - v * sn, cy + u * sn + v * c];
    const [xa, ya] = [Math.max(0, Math.min(src.w - 2, Math.floor(x))), Math.max(0, Math.min(src.h - 2, Math.floor(y)))];
    const [fx, fy] = [Math.max(0, Math.min(1, x - xa)), Math.max(0, Math.min(1, y - ya))];
    const p = ya * src.w + xa;
    out[j * w + i] = (src.data[p]! * (1 - fx) * (1 - fy) + src.data[p + 1]! * fx * (1 - fy) + src.data[p + src.w]! * (1 - fx) * fy + src.data[p + src.w + 1]! * fx * fy + 0.5) | 0;
  }
  return { w, h, data: out };
}

/**
 * What was learned from pictures of one kind: how such a picture looks, and how
 * much it varied among those it was taught with. A stand-in for a trained
 * model, and a very small one: it compares pixels, so it needs its pictures
 * to show the part at the same place.
 */
export interface Model {
  id: string; title: string; w: number; h: number; mean: Float32Array; give: Float32Array;
  /** The pictures it was taught with, and a name for what they showed then. */
  on: string[]; saw: string;
  /** What it was taught from, in words, and whether it could tell: the farthest of its own kind that it had not seen, the nearest of the others. */
  from?: string; own?: number | null; others?: number | null;
  /** The output it was taught from. */
  src?: { node: string; out: string };
}
export const MODELS = new Map<string, Model>();
const [MW, MH] = [192, 128];
/** How much two pictures of the same thing may differ at a pixel without it meaning anything. */
const GIVE = 10;
const sized = (p: Img) => (p.w === MW && p.h === MH ? p : resize(p, 0, 0, p.w, p.h, MW, MH)).data;
export function learn(id: string, title: string, pictures: Img[], on: string[] = [], saw = ''): Model {
  const all = pictures.map(sized);
  const mean = new Float32Array(MW * MH);
  const give = new Float32Array(MW * MH);
  for (let i = 0; i < mean.length; i++) {
    for (const p of all) mean[i]! += p[i]! / all.length;
    for (const p of all) give[i] = Math.max(give[i]!, Math.abs(p[i]! - mean[i]!));
    give[i]! += GIVE;
  }
  return { id, title, w: MW, h: MH, mean, give, on, saw };
}
/** Where a picture is not what was learned, and how strongly at the place where it is least so: the mean over a patch of four by four, at most 100. */
export function differs(m: Model, src: Img): { map: Img; far: number } {
  const x = sized(src);
  const { w, h } = m;
  const off = new Float32Array(w * h);
  const map = new Uint8Array(w * h);
  for (let y = 0; y < h; y++) {
    for (let u = 0; u < w; u++) {
      // Against the nearest of what was learned around this pixel: a picture that lies one pixel off is the same picture.
      let least = 255;
      for (let dy = -1; dy <= 1; dy++) for (let dx = -1; dx <= 1; dx++) {
        const q = Math.min(h - 1, Math.max(0, y + dy)) * w + Math.min(w - 1, Math.max(0, u + dx));
        least = Math.min(least, Math.max(0, Math.abs(x[y * w + u]! - m.mean[q]!) - m.give[q]!));
      }
      off[y * w + u] = least;
      // The picture itself, dimmed, with what differs bright on it.
      map[y * w + u] = Math.min(255, x[y * w + u]! * 0.28 + least * 4);
    }
  }
  let most = 0;
  for (let y = 0; y + 4 <= h; y += 2) for (let u = 0; u + 4 <= w; u += 2) {
    let sum = 0;
    for (let j = 0; j < 4; j++) for (let i = 0; i < 4; i++) sum += off[(y + j) * w + u + i]!;
    most = Math.max(most, sum / 16);
  }
  return { map: { w, h, data: map }, far: Math.min(100, Math.round(most)) };
}

const image = (id: string, name: string): Port => ({ id, name, type: 'image' });
export const KINDS: Record<string, Kind> = Object.fromEntries(([
  { id: 'picture', name: 'Picture', says: 'The picture that is looked at.', inputs: [], outputs: [image('image', 'Image')], run: () => ({}) },
  {
    id: 'smooth', name: 'Smooth', says: 'Averages each pixel with its neighbours.',
    inputs: [image('image', 'Image'), { id: 'radius', name: 'Radius', type: 'int', default: 1, min: 0, max: 8, unit: 'px' }], outputs: [image('image', 'Image')],
    run: (i) => ({ image: blur(i.image as Img, i.radius as number) }),
  },
  {
    id: 'threshold', name: 'Threshold', says: 'Keeps what is darker or brighter than a level.',
    inputs: [image('image', 'Image'), { id: 'level', name: 'Level', type: 'int', default: 128, min: 0, max: 255 }, { id: 'dark', name: 'Keep dark', type: 'bool', default: true }], outputs: [image('mask', 'Mask')],
    run: (i) => ({ mask: threshold(i.image as Img, i.level as number, i.dark as boolean) }),
  },
  {
    id: 'open', name: 'Remove Specks', says: 'Removes what is narrower than a square of this radius.',
    inputs: [image('mask', 'Mask'), { id: 'radius', name: 'Radius', type: 'int', default: 2, min: 0, max: 10, unit: 'px' }], outputs: [image('mask', 'Mask')],
    run: (i) => ({ mask: open(mask(i.mask as Img), i.radius as number) }),
  },
  {
    id: 'blobs', name: 'Find Blobs', says: 'Finds connected things of an area between two bounds.',
    inputs: [image('mask', 'Mask'), { id: 'least', name: 'Area at least', type: 'int', default: 100, min: 0, max: 30000, step: 10, unit: 'px' }, { id: 'most', name: 'Area at most', type: 'int', default: 1000, min: 0, max: 200000, step: 50, unit: 'px' }],
    outputs: [{ id: 'blobs', name: 'Blobs', type: 'blobs' }, { id: 'count', name: 'Count', type: 'int' }],
    run: (i) => { const blobs = findBlobs(mask(i.mask as Img), i.least as number, i.most as number); return { blobs, count: blobs.length }; },
  },
  {
    id: 'range', name: 'In Range', says: 'Says whether a number lies between two bounds.',
    inputs: [{ id: 'value', name: 'Value', type: 'int' }, { id: 'least', name: 'At least', type: 'int', default: 1, min: 0, max: 100 }, { id: 'most', name: 'At most', type: 'int', default: 1, min: 0, max: 100 }], outputs: [{ id: 'ok', name: 'Within', type: 'bool' }],
    run: (i) => ({ ok: (i.value as number) >= (i.least as number) && (i.value as number) <= (i.most as number) }),
  },
  {
    id: 'both', name: 'Both', says: 'True when both are.',
    inputs: [{ id: 'a', name: 'First', type: 'bool' }, { id: 'b', name: 'Second', type: 'bool' }], outputs: [{ id: 'ok', name: 'Result', type: 'bool' }],
    run: (i) => ({ ok: (i.a as boolean) && (i.b as boolean) }),
  },
  {
    id: 'area', name: 'Total Area', says: 'Adds up the areas of what was found.',
    inputs: [{ id: 'blobs', name: 'Blobs', type: 'blobs' }], outputs: [{ id: 'area', name: 'Area', type: 'int' }],
    run: (i) => ({ area: (i.blobs as Blob[]).reduce((sum, b) => sum + b.area, 0) }),
  },
  {
    id: 'cut', name: 'Cut Out', says: 'The part of the picture around the largest thing found, turned upright, always at one size.',
    inputs: [image('image', 'Image'), { id: 'around', name: 'Around', type: 'blobs' }], outputs: [image('image', 'Image')],
    run: (i) => ({ image: cutOut(i.image as Img, i.around as Blob[]) }),
  },
  {
    // What it learned is not in the workflow: the node names its model, as a node of OpenVision names a model file.
    id: 'model', name: 'Model', says: 'Says how far a picture is from those it was taught with.', only: true,
    inputs: [image('image', 'Image')], outputs: [image('map', 'Where it differs'), { id: 'far', name: 'Difference', type: 'int' }],
    run: (i, n) => { const m = MODELS.get(n.model ?? ''); if (!m) throw new Error('Its model is not there'); return differs(m, i.image as Img); },
  },
  {
    // The checks of an outcome are inputs it gets one by one: its ports are derived from its rules (`kindOf`).
    id: 'outcome', name: 'Outcome', says: 'Says what the part is: the class of the first check that applies, in their order.', only: true,
    inputs: [{ id: 'new', name: 'Drag a Yes or No here', type: 'bool', optional: true }], outputs: [{ id: 'outcome', name: 'Outcome', type: 'class' }],
    run: (i, n): Record<string, Value> => {
      // In their order: a check that applies decides, and one that gave nothing leaves the part without an answer, which is not the same as bad.
      for (const r of n.rules ?? []) {
        if (i[r.port] === undefined) return {};
        if (i[r.port] === r.when) return { outcome: r.cls };
      }
      return { outcome: n.otherwise ?? '' };
    },
  },
] satisfies Kind[]).map((k) => [k.id, k]));

export type Binding = { const: number | boolean } | { from: string; out: string };
export interface NodeDoc { id: string; kind: string; title: string; inputs: Record<string, Binding>; /** Of an outcome: its checks in their order, and the class when none applies. */ rules?: Rule[]; otherwise?: string; /** Of a model node: which model it asks. */ model?: string }
export type Doc = readonly NodeDoc[];

/** What a node gave: its values, or why there are none: it failed, an input of it has nothing, or a node before it gave nothing. */
export interface Told { outputs?: Record<string, Value>; error?: string; needs?: string; unreached?: string; ms: number }

const derived = new WeakMap<NodeDoc, Kind>();
/** What a node is. A node with rules has one input for each, before those of its kind. */
export function kindOf(n: NodeDoc): Kind {
  const kind = KINDS[n.kind]!;
  if (!n.rules) return kind;
  let k = derived.get(n);
  if (!k) derived.set(n, (k = { ...kind, inputs: [...n.rules.map((r): Port => ({ id: r.port, name: 'Check', type: 'bool', rule: r })), ...kind.inputs] }));
  return k;
}
/** A node reads something else at a port. A wire into the free port of an outcome becomes a check of its own: bad when it is not so. */
export function bind(doc: Doc, node: string, port: string, b: Binding): Doc {
  return doc.map((n) => {
    if (n.id !== node) return n;
    if (!n.rules || !kindOf(n).inputs.find((p) => p.id === port)?.optional) return { ...n, inputs: { ...n.inputs, [port]: b } };
    let i = 1;
    while (n.rules.some((r) => r.port === `r${i}`)) i++;
    return { ...n, inputs: { ...n.inputs, [`r${i}`]: b }, rules: [...n.rules, { port: `r${i}`, when: false, cls: 'bad' }] };
  });
}
export const bound = (n: NodeDoc, p: Port): Binding | undefined => n.inputs[p.id] ?? (p.default === undefined ? undefined : { const: p.default });

/** The nodes in an order in which each comes after what it reads. */
export function order(doc: Doc): NodeDoc[] {
  const by = new Map(doc.map((n) => [n.id, n]));
  const done = new Set<string>();
  const out: NodeDoc[] = [];
  const visit = (n: NodeDoc) => {
    if (done.has(n.id)) return;
    done.add(n.id);
    for (const b of Object.values(n.inputs)) if ('from' in b && by.has(b.from)) visit(by.get(b.from)!);
    out.push(n);
  };
  doc.forEach(visit);
  return out;
}

/** Whether `node` reads `from`, directly or through others. */
export function reads(doc: Doc, node: string, from: string): boolean {
  if (node === from) return true;
  const n = doc.find((x) => x.id === node);
  return !!n && Object.values(n.inputs).some((b) => 'from' in b && reads(doc, b.from, from));
}

/** A name for what each node computes: equal names, equal results. */
export function keys(doc: Doc, sample: string): Map<string, string> {
  const out = new Map<string, string>();
  for (const n of order(doc)) {
    const parts = kindOf(n).inputs.map((p) => {
      const b = bound(n, p);
      return !b ? '?' : 'const' in b ? String(b.const) : `(${out.get(b.from) ?? '?'}).${b.out}`;
    });
    if (n.rules) parts.push(JSON.stringify(n.rules), n.otherwise ?? '');
    if (n.model) parts.push(n.model);
    out.set(n.id, n.kind === 'picture' ? `picture:${sample}` : `${n.kind}[${parts.join(',')}]`);
  }
  return out;
}

const bytes = (t: Told) => 64 + Object.values(t.outputs ?? {}).reduce((sum: number, v) => sum + (isImg(v) ? v.data.length : isBlobs(v) ? v.length * 40 : 8), 0);

/** Results kept to be used again, the least recently used let go first. */
export class Cache {
  #held = new Map<string, Told>();
  #size = 0;
  #limit: number;
  constructor(limit: number) { this.#limit = limit; }
  get(key: string): Told | undefined {
    const t = this.#held.get(key);
    if (t) { this.#held.delete(key); this.#held.set(key, t); }
    return t;
  }
  /** Without counting as a use. */
  look = (key: string | undefined) => (key === undefined ? undefined : this.#held.get(key));
  set(key: string, t: Told) {
    const old = this.#held.get(key);
    if (old) { this.#size -= bytes(old); this.#held.delete(key); }
    this.#held.set(key, t);
    this.#size += bytes(t);
    for (const [k, v] of this.#held) {
      if (this.#size <= this.#limit || k === key) break;
      this.#held.delete(k);
      this.#size -= bytes(v);
    }
  }
}

/** Where results are kept. */
export interface Store { get(key: string): Told | undefined; set(key: string, t: Told): void }

/** Runs one node from what its inputs gave. Asks the cache first. */
export function runNode(n: NodeDoc, key: string, keyOf: Map<string, string>, cache: Store, picture: () => Img): { told: Told; reused: boolean } {
  const known = cache.get(key);
  if (known) return { told: known, reused: true };
  const began = performance.now();
  let told: Told;
  if (n.kind === 'picture') told = { outputs: { image: picture() }, ms: 0 };
  else {
    const inputs: Record<string, Value> = {};
    let stop: Told | null = null;
    for (const p of kindOf(n).inputs) {
      const b = bound(n, p);
      if (!b && p.optional) continue;
      if (!b) { stop = { needs: p.name, ms: 0 }; break; }
      if ('const' in b) { inputs[p.id] = b.const; continue; }
      const up = cache.get(keyOf.get(b.from) ?? '');
      // Let go by the cache in the meantime: not an answer worth keeping.
      if (!up) return { told: { unreached: b.from, ms: 0 }, reused: false };
      const v = up.outputs?.[b.out];
      // A check is asked only if no check before it applied: that it gave nothing is for the node to deal with.
      if (v === undefined && p.rule) continue;
      if (v === undefined) { stop = { unreached: up.unreached ?? b.from, ms: 0 }; break; }
      inputs[p.id] = v;
    }
    if (stop) told = stop;
    else {
      try { told = { outputs: kindOf(n).run(inputs, n), ms: 0 }; }
      catch (e) { told = { error: e instanceof Error ? e.message : String(e), ms: 0 }; }
    }
  }
  told.ms = performance.now() - began;
  cache.set(key, told);
  return { told, reused: false };
}

export function same(a: Value | undefined, b: Value | undefined): boolean {
  if (a === b) return true;
  if (a === undefined || b === undefined) return false;
  if (isImg(a) && isImg(b)) {
    if (a.w !== b.w || a.h !== b.h) return false;
    for (let i = 0; i < a.data.length; i++) if (a.data[i] !== b.data[i]) return false;
    return true;
  }
  if (isBlobs(a) && isBlobs(b)) return JSON.stringify(a) === JSON.stringify(b);
  return false;
}
/** Whether two answers of a node are the same answer. */
export function sameTold(a: Told | undefined, b: Told | undefined): boolean {
  if (a === b) return true;
  if (!a || !b) return false;
  if (a.error !== b.error || a.needs !== b.needs || !!a.unreached !== !!b.unreached || !a.outputs !== !b.outputs) return false;
  return Object.keys(a.outputs ?? {}).every((k) => same(a.outputs![k], b.outputs?.[k]));
}

/** The workflow the page starts with: three screws on a plate that is there. The classes are those of the example's dataset. */
export const START: Doc = [
  { id: 'picture', kind: 'picture', title: 'Picture', inputs: {} },
  { id: 'smooth', kind: 'smooth', title: 'Smooth', inputs: { image: { from: 'picture', out: 'image' }, radius: { const: 1 } } },
  { id: 'dark', kind: 'threshold', title: 'Dark Things', inputs: { image: { from: 'smooth', out: 'image' }, level: { const: 90 }, dark: { const: true } } },
  { id: 'clean', kind: 'open', title: 'Remove Specks', inputs: { mask: { from: 'dark', out: 'mask' }, radius: { const: 4 } } },
  { id: 'screws', kind: 'blobs', title: 'Find Screws', inputs: { mask: { from: 'clean', out: 'mask' }, least: { const: 250 }, most: { const: 600 } } },
  { id: 'three', kind: 'range', title: 'Three Screws', inputs: { value: { from: 'screws', out: 'count' }, least: { const: 3 }, most: { const: 3 } } },
  { id: 'bright', kind: 'threshold', title: 'Bright Things', inputs: { image: { from: 'smooth', out: 'image' }, level: { const: 110 }, dark: { const: false } } },
  { id: 'plate', kind: 'blobs', title: 'Find Plate', inputs: { mask: { from: 'bright', out: 'mask' }, least: { const: 20000 }, most: { const: 200000 } } },
  { id: 'cut', kind: 'cut', title: 'Plate Only', inputs: { image: { from: 'smooth', out: 'image' }, around: { from: 'plate', out: 'blobs' } } },
  { id: 'present', kind: 'range', title: 'One Plate', inputs: { value: { from: 'plate', out: 'count' }, least: { const: 1 }, most: { const: 1 } } },
  { id: 'outcome', kind: 'outcome', title: 'Outcome', inputs: { r1: { from: 'present', out: 'ok' }, r2: { from: 'three', out: 'ok' } }, rules: [{ port: 'r1', when: false, cls: 'unknown' }, { port: 'r2', when: false, cls: 'bad' }], otherwise: 'good' },
];
/** What the workflow gives to the outside. */
export const PUBLISHED = [{ node: 'screws', out: 'count', name: 'Screws' }, { node: 'outcome', out: 'outcome', name: 'Outcome' }] as const;

export function parsePgm(b: Uint8Array): Img {
  const [w, h] = new TextDecoder().decode(b.subarray(0, 32)).split(/\s+/).slice(1, 3).map(Number) as [number, number];
  return { w, h, data: b.subarray(b.length - w * h) };
}
