// The live graph: what is kept, what is in the hand, and how the two differ.
// In the application the session holds the workflow and `preview` answers for
// a list of edits; here the page does both. `hand` is such a list that was not
// sent as a change: a value that is pulled, a wire held over a port, a node
// that is highlighted in the list of those that fit, a node held over a wire.
import { Cache, KINDS, MODELS, PUBLISHED, START, bind, bound, differs, learn, isBlobs, isImg, keys, kindOf, order, parsePgm, reads, runNode, same, sameTold, type Binding, type Doc, type Img, type NodeDoc, type Port, type Rule, type Store, type Told, type Value } from './engine';

const files = import.meta.glob('../../../../examples/industrial-inspection/*.pgm', { query: '?url', import: 'default', eager: true }) as Record<string, string>;
const urls = new Map(Object.entries(files).map(([path, url]) => [path.split('/').at(-1)!.replace('.pgm', ''), url]));
// The dataset of the example, as it is in the repository: its pictures, and for each the outcome a person expects.
interface DatasetFile { name: string; outcomes: { id: string; name: string; color: string; acceptance: string }[]; samples: { name: string; expected_outcome?: string }[] }
const dataset = Object.values(import.meta.glob('../../../../examples/industrial-inspection/parts.ovdata.json', { import: 'default', eager: true }) as Record<string, DatasetFile>)[0]!;
export const DATASET = dataset.name;
export const SAMPLES = dataset.samples.map((s) => s.name).filter((s) => urls.has(s));
/** Samples the file names without a picture being there. */
export const MISSING = dataset.samples.map((s) => s.name).filter((s) => !urls.has(s));
/** A class of the dataset: what a person says a part is, and what the workflow may say. */
export interface Label { id: string; name: string; color: string; accepts: boolean }
export const LABELS: Label[] = dataset.outcomes.map((o) => ({ id: o.id, name: o.name, color: o.color, accepts: o.acceptance === 'accept' }));
export const classOf = (id: unknown) => LABELS.find((l) => l.id === id);
/** The labels as the dataset file has them: the class a person expects, by picture. */
type Labels = Record<string, string>;
export const LABELLED: Labels = Object.fromEntries(dataset.samples.flatMap((s) => (classOf(s.expected_outcome) ? [[s.name, s.expected_outcome!]] : [])));
/** Whether the workflow says the class of the label. No answer is not an answer that disagrees. */
export type Verdict = 'right' | 'wrong' | 'none' | 'unlabelled';
function verdict(sums: (Value | null)[] | undefined, label: string | undefined): Verdict | undefined {
  if (!sums) return undefined;
  const says = sums.at(-1);
  return !label ? 'unlabelled' : typeof says !== 'string' || !says ? 'none' : says === label ? 'right' : 'wrong';
}
/** Where a picture is kept: to learn from, or away from everything until a result is tested. */
export type Part = 'train' | 'test';
export type Filter = 'all' | 'wrong' | 'changed' | `label:${string}`;
/** A value before an output, and where the output becomes another one. */
export interface Move {
  id: string; node: string; title: string; port: Port; value: number | boolean;
  /** What the output is at the values that were tried, in their order. */
  samples: { v: number; out: string; same: boolean }[];
  below?: { at: number; out: string }; above?: { at: number; out: string };
  /** For a switch: what the output becomes when it is turned. */
  flip?: string;
  /** How far the nearest other answer is, as a part of the value as it is. */
  margin: number;
}
export interface Moves { node: string; out: string; name: string; now: string; rows: Move[] | null; done: number; all: number }
export const nameOf = (s: string) => s.replaceAll('_', ' ').replace(/^./, (c) => c.toUpperCase());

export const WIDTH = 208;
/** From one column of nodes to the next. */
const PITCH = 270;
export interface Point { x: number; y: number }
export type Places = Record<string, Point>;
export interface Wire { from: string; out: string; to: string; port: string }
/** What is in the hand: the workflow as it would be, where its nodes would be, and the node it is about. */
export interface Hand {
  kind: 'value' | 'wire' | 'add' | 'insert' | 'rule' | 'mute';
  word: 'Preview' | 'If connected' | 'If added' | 'If inserted' | 'If muted';
  what: string;
  doc: Doc;
  wire?: { to: string; port: string };
  at?: Places;
  node?: string;
  /** The node that is looked past: it stays where it is, and nothing reads it. */
  muted?: string;
}
/** A node of the list of those that fit: choosing it keeps what highlighting it shows. */
/** A row of a list: a workflow that highlighting shows and choosing keeps, or something that is simply done. */
export interface Row { id: string; name: string; kind?: string; dot?: string; says?: string; hand?: Hand; act?: () => void }
/** A picture as a model would get it: what the output gives on it, and what it is for. */
export interface Lesson { sample: string; label: Label | null; value: Img | undefined; /** Taught with, asked afterwards, or neither, and then why. */ role: 'learn' | 'check' | 'none'; why: string }
/** A model that is taught from an output: asked for, being taught, or taught and offered as a node. */
export interface Teach {
  node: string; out: string; name: string;
  /** The model node that is taught again, if it is one. */
  again?: string;
  state: 'ask' | 'teaching' | 'taught';
  done: number; all: number;
  model?: string;
  /** How far each picture is from what was learned. Of a picture it learned from: asked of a model taught without it; none where there was no other. */
  far: Record<string, number | null>;
  /** Whether it can tell: the farthest of its own kind that it had not seen, and the nearest of the others. */
  own: number | null; others: number | null;
  /** Also a check of the outcome: more than this is not of its kind. */
  check: boolean; most: number;
}
export interface Menu { title: string; none: string; side: 'beside' | 'below' | 'here'; /** Its rows are names, not nodes. */ plain?: boolean; x: number; y: number; rows: Row[]; index: number }
interface Step { doc: Doc; what: string; at?: { from: Places; to: Places }; labels: Labels }
/** The workflow a change is compared with, how the change came about, and where its nodes were. */
interface Prior extends Step { as: 'Kept' | 'Undone' | 'Done again'; then?: Places }
/** How a node looks: as it is, not computed yet, different in the hand, different since the last change. */
export type Look = 'plain' | 'waiting' | 'preview' | 'changed';
export interface NodeView { told: Told | undefined; look: Look; was?: Told }
export interface Delta { name: string; from: string; to: string; share?: number }
export interface Change { node: string; title: string; outs: Delta[]; says?: string; bad?: boolean }
export type Density = 'names' | 'ports' | 'pictures';
export interface Shown { node: string; out: string }

const A_TYPE: Record<string, string> = { image: 'a picture', blobs: 'shapes', int: 'a number', bool: 'a Yes or No', class: 'a class' };
const sleep = (ms: number) => new Promise<void>((r) => setTimeout(r, ms));
const docKeys = new WeakMap<Doc, string>();
const docKey = (d: Doc) => docKeys.get(d) ?? (docKeys.set(d, JSON.stringify(d)), docKeys.get(d)!);

export function say(v: Value | undefined | null, _port?: { name: string }): string {
  if (v === undefined || v === null) return 'none';
  if (typeof v === 'boolean') return v ? 'Yes' : 'No';
  if (typeof v === 'string') return classOf(v)?.name ?? (v || 'none');
  if (typeof v === 'number') return String(v);
  if (isBlobs(v)) return `${v.length} found`;
  return '';
}

class Live {
  ready = $state(false);
  doc = $state.raw<Doc>(START);
  at = $state.raw<Places>({
    picture: { x: 0, y: 150 }, smooth: { x: 270, y: 150 },
    dark: { x: 540, y: 0 }, clean: { x: 810, y: 0 }, screws: { x: 1080, y: 0 }, three: { x: 1350, y: 60 },
    bright: { x: 540, y: 330 }, plate: { x: 810, y: 330 }, present: { x: 1080, y: 390 }, outcome: { x: 1620, y: 200 }, cut: { x: 1080, y: 690 },
  });
  sample = $state('nominal');
  /** What each step is made to take, to see how waiting looks. */
  delay = $state(0);
  density = $state<Density>('pictures');
  zoom = $state(1);
  selected = $state<string | null>(null);
  hand = $state.raw<Hand | null>(null);
  /** The workflow before the last change, while its marks are shown. */
  prior = $state.raw<Prior | null>(null);
  before = $state(false);
  peek = $state.raw<(Shown & { at: DOMRect }) | null>(null);
  pin = $state.raw<Shown | null>(null);
  /** The list of nodes that fit, while it is open. */
  menu = $state.raw<Menu | null>(null);
  /** What moves an output, while that is asked. */
  moves = $state.raw<Moves | null>(null);
  /** A model taught from an output, while that is asked. */
  teach = $state.raw<Teach | null>(null);
  #teaching = 0;
  #models = 0;
  /** What people said of the pictures. Changing one is a step like any other. */
  labels = $state.raw<Labels>(LABELLED);
  label = (sample: string) => classOf(this.labels[sample]) ?? null;
  /** How the dataset is divided. A picture of the test is never taught with and never asked while teaching. */
  parts = $state.raw<Record<string, Part>>({});
  filter = $state<Filter>('all');
  /** The pictures that are gone through: those that met the filter when it was chosen. They stay while they are worked on. */
  working = $state.raw<string[]>(SAMPLES);
  /** A node that is carried over the graph: one of the workflow, or a new one of a kind. */
  carry = $state.raw<{ kind: string; node?: string } | null>(null);
  /** What the graph lends the library, which is outside it: carrying a kind over the wires, and adding one (a double-click or Enter on its row). */
  tray: { pick(e: PointerEvent & { currentTarget: HTMLElement }, kind: string): void; press(kind: string): void } | null = null;
  past = $state.raw<Step[]>([]);
  future = $state.raw<Step[]>([]);
  said = $state('');
  work = $state.raw<{ ms: number; ran: number; reused: number } | null>(null);
  busy = $state(false);

  #rev = $state(0);
  #cache = new Cache(192 << 20);
  #pictures = new Map<string, Img>();
  #sums = new Map<string, (Value | null)[]>();
  #last = new Map<string, Told>();
  #differ = new Map<string, boolean>();
  #token = 0;
  #rest = 0;
  /** Results of values that were only tried: kept apart, so that they push nothing out that is shown. */
  #tried = new Cache(96 << 20);
  #probing = 0;
  #ranked: string[] | null = null;

  keptKeys = $derived(keys(this.doc, this.sample));
  handKeys = $derived(this.hand ? keys(this.hand.doc, this.sample) : null);
  priorKeys = $derived(this.prior ? keys(this.prior.doc, this.sample) : null);

  async load() {
    if (this.ready) return;
    await Promise.all(SAMPLES.map(async (s) => this.#pictures.set(s, parsePgm(new Uint8Array(await (await fetch(urls.get(s)!)).arrayBuffer())))));
    this.ready = true;
    this.#kick();
  }
  picture = (sample = this.sample) => (void this.ready, this.#pictures.get(sample));
  /** A node by its name: of the workflow, else one that is only in the hand, else one that was there before. */
  node = (id: string) => this.doc.find((n) => n.id === id) ?? this.hand?.doc.find((n) => n.id === id) ?? this.prior?.doc.find((n) => n.id === id);
  /** How far below its top a node takes its first wire, as nodes are drawn now. */
  get handle(): number {
    return this.density === 'pictures' ? 192 : this.density === 'ports' ? 45 : 15;
  }
  /** The workflow that is drawn: the one in the hand, the kept one, or, while B is held, the one before. */
  get drawn(): Doc {
    return this.before ? (this.hand ? this.doc : (this.prior?.doc ?? this.doc)) : (this.hand?.doc ?? this.doc);
  }
  /** Where its nodes are drawn. */
  get places(): Places {
    if (this.before) return this.hand || !this.prior?.then ? this.at : { ...this.at, ...this.prior.then };
    return this.hand?.at ? { ...this.at, ...this.hand.at } : this.at;
  }

  // ---- what is shown ----

  /** A node as it is to be drawn now. Asked without `before`, it says what the change did even while the old state is shown. */
  view(id: string, before = this.before): NodeView {
    void this.#rev;
    const kk = this.keptKeys.get(id);
    const kept = this.#cache.look(kk);
    const stale: NodeView = { told: this.#last.get(id), look: 'waiting' };
    if (this.hand && this.handKeys) {
      const hk = this.handKeys.get(id);
      if (before || hk === kk) return kept ? { told: kept, look: 'plain' } : stale;
      const ghost = this.#cache.look(hk);
      if (!ghost) return { told: kept ?? stale.told, look: 'waiting' };
      if (!kk) return { told: ghost, look: 'preview' };
      return kept && this.#differs(hk!, ghost, kk!, kept) ? { told: ghost, look: 'preview', was: kept } : { told: ghost, look: 'plain' };
    }
    if (this.prior && this.priorKeys) {
      const pk = this.priorKeys.get(id);
      const was = this.#cache.look(pk);
      if (before) return was ? { told: was, look: 'plain' } : stale;
      if (!kept) return { told: was ?? stale.told, look: 'waiting' };
      if (!pk) return { told: kept, look: 'changed' };
      return pk !== kk && was && this.#differs(kk!, kept, pk!, was) ? { told: kept, look: 'changed', was } : { told: kept, look: 'plain' };
    }
    return kept ? { told: kept, look: 'plain' } : stale;
  }
  #differs(ka: string, a: Told, kb: string, b: Told): boolean {
    const key = `${ka}\n${kb}`;
    let d = this.#differ.get(key);
    if (d === undefined) {
      if (this.#differ.size > 4000) this.#differ.clear();
      d = !sameTold(a, b);
      this.#differ.set(key, d);
    }
    return d;
  }

  /** How one output of a node is to be drawn: a node that differs may still give the same here. */
  lookOf(id: string, out: string): Look {
    const v = this.view(id);
    return v.was && same(v.was.outputs?.[out], v.told?.outputs?.[out]) ? 'plain' : v.look;
  }
  /** Why a node gave nothing, in words. */
  why(t: Told | undefined, look: Look): string {
    if (t?.error) return `${look === 'preview' ? 'Would fail' : 'Failed'}: ${t.error}`;
    if (t?.needs) return `Needs ${t.needs}`;
    if (t?.unreached) return `Not reached: ${this.node(t.unreached)?.title ?? t.unreached} gave nothing`;
    return '';
  }
  /** The output of a node that is a picture: an image first, else shapes. */
  main(id: string): Port | undefined {
    const n = this.node(id);
    const outs = n ? kindOf(n).outputs : [];
    return outs.find((p) => p.type === 'image') ?? outs.find((p) => p.type === 'blobs');
  }
  /** What the viewer shows for a node: its picture, or the one of what it reads. */
  pictureOf(id: string): Shown | null {
    const n = this.node(id);
    if (!n) return null;
    const p = this.main(id);
    if (p) return { node: id, out: p.id };
    for (const b of Object.values(n.inputs)) if ('from' in b) { const up = this.pictureOf(b.from); if (up) return up; }
    return null;
  }
  /** In the viewer: what is pinned, else what the pointer rests on, else what is selected. */
  get shown(): Shown | null {
    const held = this.hand?.node && !this.before ? this.pictureOf(this.hand.node) : null;
    return this.pin ?? this.peek ?? held ?? (this.selected ? this.pictureOf(this.selected) : null) ?? this.pictureOf(PUBLISHED.at(-1)!.node);
  }

  /** What differs from the workflow as it was (kept), or as it is (in the hand). */
  get changes(): Change[] {
    if (!this.hand && !this.prior) return [];
    // A node that is there no more: only said, it has nothing to show.
    const gone = this.hand || !this.prior ? [] : this.prior.doc.filter((n) => !this.doc.some((x) => x.id === n.id)).map((n): Change => ({ node: n.id, title: n.title, outs: [], says: 'taken away' }));
    return [...gone, ...this.#differing()];
  }
  #differing(): Change[] {
    return (this.hand?.doc ?? this.doc).flatMap((n): Change[] => {
      const v = this.view(n.id, false);
      if (v.look !== 'preview' && v.look !== 'changed') return [];
      // A node that gave nothing before has nothing to be compared with.
      const outs = !v.was?.outputs ? [] : kindOf(n).outputs.flatMap((p): Delta[] => {
        const [a, b] = [v.was?.outputs?.[p.id], v.told?.outputs?.[p.id]];
        if (same(a, b)) return [];
        return [{ name: p.name, from: say(a), to: say(b), share: isImg(a) && isImg(b) ? share(a, b) : undefined }];
      });
      const why = this.why(v.told, 'preview');
      const says = why ? why.replace(/^./, (c) => c.toLowerCase()) : !v.was ? 'added' : !v.was.outputs ? 'gives an answer now' : undefined;
      return [{ node: n.id, title: n.title, outs, says, bad: !!v.told?.error }];
    });
  }
  /** How many nodes the change can reach, and how many of them answered. */
  get reach(): { all: number; back: number } {
    void this.#rev;
    const [now, then] = this.hand ? [this.handKeys!, this.keptKeys] : this.prior ? [this.keptKeys, this.priorKeys!] : [this.keptKeys, this.keptKeys];
    const ids = [...now.keys()].filter((id) => now.get(id) !== then.get(id));
    return { all: ids.length, back: ids.filter((id) => this.#cache.look(now.get(id))).length };
  }
  /** What the workflow gives to the outside, before and now. */
  get published(): Delta[] {
    return PUBLISHED.flatMap((p): Delta[] => {
      const v = this.view(p.node, false);
      if (!v.was) return [];
      const [a, b] = [v.was.outputs?.[p.out], v.told?.outputs?.[p.out]];
      return same(a, b) ? [] : [{ name: p.name, from: say(a ?? null, p), to: say(b ?? null, p) }];
    });
  }
  /** What a picture gives under the workflow that is shown, and under the one it is compared with. */
  outcome(sample: string): { shown: (Value | null)[] | undefined; now: (Value | null)[] | undefined; was: (Value | null)[] | undefined; differs: boolean; flipped: boolean; verdict: Verdict | undefined; fixed: boolean; broken: boolean; relabelled: boolean } {
    void this.#rev;
    const other = this.hand ? this.doc : this.prior?.doc;
    const now = this.#sums.get(docKey(this.hand?.doc ?? this.doc) + sample);
    const was = other ? this.#sums.get(docKey(other) + sample) : undefined;
    const differs = !!now && !!was && now.some((v, i) => v !== was[i]);
    const shown = this.before && other ? was : now;
    // A label that was changed is compared with what it was, as a workflow is.
    const then = (this.hand ? undefined : this.prior?.labels) ?? this.labels;
    const [vNow, vWas] = [verdict(now, this.labels[sample]), verdict(was, then[sample])];
    return { shown, now, was, differs, flipped: differs && now!.at(-1) !== was!.at(-1), verdict: this.before && other ? vWas : vNow, fixed: vNow === 'right' && !!vWas && vWas !== 'right', broken: vWas === 'right' && !!vNow && vNow !== 'right', relabelled: this.labels[sample] !== then[sample] };
  }
  get pictures(): { done: number; differ: string[]; flipped: string[]; fixed: string[]; broken: string[]; right: number; none: number; labelled: number } {
    const all = SAMPLES.map((s) => [s, this.outcome(s)] as const);
    const of = (f: (o: ReturnType<Live['outcome']>) => boolean) => all.filter(([, o]) => f(o)).map(([s]) => s);
    return {
      done: of((o) => !!o.now && (!!o.was || (!this.hand && !this.prior))).length, differ: of((o) => o.differs), flipped: of((o) => o.flipped), fixed: of((o) => o.fixed), broken: of((o) => o.broken),
      right: of((o) => o.verdict === 'right').length, none: of((o) => o.verdict === 'none').length, labelled: SAMPLES.filter((s) => this.labels[s]).length,
    };
  }
  /** Whether a picture is one of those a filter asks for, as things are now. */
  meets(filter: Filter, sample: string): boolean {
    if (filter === 'all') return true;
    const o = this.outcome(sample);
    if (filter === 'wrong') return o.verdict === 'wrong' || o.verdict === 'none';
    if (filter === 'changed') return o.differs;
    return this.labels[sample] === filter.slice(6);
  }
  choose(filter: Filter) {
    this.filter = filter;
    this.working = SAMPLES.filter((s) => this.meets(filter, s));
  }
  /** To the next or the one before of the pictures that are gone through. */
  step(by: 1 | -1) {
    const set = this.working.length ? this.working : SAMPLES;
    const i = set.indexOf(this.sample);
    const next = i < 0 ? set[by > 0 ? 0 : set.length - 1] : set[i + by];
    if (next) this.show(next);
  }

  // ---- what the hand does ----

  /** A value in the hand: nothing is changed. Back at what it was, nothing is in the hand. */
  hold(node: string, port: string, value: number | boolean) {
    const n = this.node(node);
    const p = n && kindOf(n).inputs.find((x) => x.id === port);
    if (!n || !p) return;
    const b = bound(n, p);
    const old = b && 'const' in b ? b.const : undefined;
    if (old === value) { this.drop(); return; }
    this.hand = { kind: 'value', word: 'Preview', what: `${n.title} · ${p.name} ${say(old)} → ${say(value)}`, doc: rebound(this.doc, node, port, { const: value }) };
    this.#kick();
  }
  /** Whether this output may go into this input: the types agree, it is not there already and nothing would read itself. */
  fits(from: string, out: string | null | undefined, to: string, port: string | null | undefined): boolean {
    const [a, b] = [this.node(from), this.node(to)];
    const [o, i] = [a && kindOf(a).outputs.find((p) => p.id === out), b && kindOf(b).inputs.find((p) => p.id === port)];
    if (!a || !b || !o || !i || o.type !== i.type || reads(this.doc, from, to)) return false;
    const now = b.inputs[i.id];
    return !(now && 'from' in now && now.from === from && now.out === out);
  }
  #wire(from: string, out: string, to: string, port: string): Hand | null {
    if (!this.fits(from, out, to, port)) return null;
    const [a, b] = [this.node(from)!, this.node(to)!];
    const now = b.inputs[port];
    const old = now && 'from' in now ? this.node(now.from) : undefined;
    const name = (n: NodeDoc, side: 'inputs' | 'outputs', id: string) => `${n.title} › ${kindOf(n)[side].find((p) => p.id === id)!.name}`;
    return { kind: 'wire', word: 'If connected', what: `${name(a, 'outputs', out)} ${kindOf(b).inputs.find((p) => p.id === port)?.optional ? `as a check of ${b.title}` : `into ${name(b, 'inputs', port)}`}${old ? `, instead of ${old.title}` : ''}`, doc: bind(this.doc, to, port, { from, out }), wire: { to, port } };
  }
  /** A wire held over a port that fits. */
  offer(from: string, out: string, to: string, port: string) {
    const hand = this.#wire(from, out, to, port);
    if (!hand) return;
    this.hand = hand;
    this.#kick();
  }
  drop(kind?: Hand['kind']) {
    if (!this.hand || (kind && this.hand.kind !== kind)) return;
    this.hand = null;
    this.menu = null;
    this.#kick();
  }
  /** Letting go: what was in the hand becomes the workflow. One command, one step back. */
  keep() {
    if (this.hand?.kind === 'mute') { this.takeOut(); return; }
    if (this.hand) this.#commit(this.hand.doc, this.hand.what, this.hand.at, this.hand.node);
  }

  // ---- a node that is looked past ----

  /**
   * The workflow as it would be if a node were not there: whoever reads one of its outputs reads, in its place,
   * what the node itself read of that type. Where nothing can stand in, the reason. The node stays in the
   * workflow that is looked at, so that it is drawn where it is; only taking it out removes it.
   */
  without(id: string): { doc: Doc; what: string } | { why: string } {
    const n = this.doc.find((x) => x.id === id);
    if (!n) return { why: 'It is not in the workflow.' };
    const k = kindOf(n);
    const readers = this.doc.flatMap((r) => Object.entries(r.inputs).flatMap(([port, b]) => ('from' in b && b.from === id ? [{ to: r, port, out: b.out }] : [])));
    if (!readers.length) return { why: `Nothing reads ${n.title}, so the rest is the same without it.` };
    const stand = new Map<string, { from: string; out: string }>();
    for (const out of new Set(readers.map((r) => r.out))) {
      const o = k.outputs.find((p) => p.id === out)!;
      const b = k.inputs.map((p) => (p.type === o.type ? n.inputs[p.id] : undefined)).find((x) => x && 'from' in x);
      if (!b || !('from' in b)) return { why: `Nothing can stand in for ${o.name}: ${n.title} gives ${A_TYPE[o.type]} and reads none.` };
      stand.set(out, { from: b.from, out: b.out });
    }
    let doc = this.doc;
    for (const r of readers) doc = doc.map((x) => (x.id === r.to.id ? { ...x, inputs: { ...x.inputs, [r.port]: stand.get(r.out)! } } : x));
    const names = [...new Set(readers.map((r) => r.to.title))];
    const who = names.length > 3 ? `${names.slice(0, 2).join(', ')} and ${names.length - 2} more` : names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names.at(-1)}` : names[0]!;
    const all = [...new Map([...stand.values()].map((s) => [`${s.from}\n${s.out}`, s])).values()];
    const src = all.length === 1 ? this.node(all[0]!.from) : undefined;
    const instead = src ? `${src.title} › ${kindOf(src).outputs.find((p) => p.id === all[0]!.out)?.name}` : `what ${n.title} read`;
    return { doc, what: `${n.title}: ${who} ${names.length > 1 ? 'read' : 'reads'} ${instead} instead` };
  }
  /** The node that is looked past now. */
  get muted(): string | undefined {
    return this.hand?.kind === 'mute' && !this.before ? this.hand.muted : undefined;
  }
  /** Looking past a node, and back. Nothing is changed. */
  mute(id: string): boolean {
    if (this.hand?.kind === 'mute' && this.hand.muted === id) { this.drop(); return false; }
    const w = this.without(id);
    if ('why' in w) { this.said = w.why; return false; }
    this.leave();
    this.menu = null;
    this.hand = { kind: 'mute', word: 'If muted', what: w.what, doc: w.doc, muted: id };
    this.#kick();
    return true;
  }
  /** The node that is looked past is taken out, and what read it stays wired as it was looked at. One step. */
  takeOut() {
    const id = this.hand?.kind === 'mute' ? this.hand.muted : undefined;
    const n = id && this.node(id);
    if (!n || !this.hand) return;
    const doc = this.hand.doc.filter((x) => x.id !== id);
    if (this.selected === id) this.selected = null;
    this.#commit(doc, `${n.title} taken out`);
  }

  // ---- nodes that are not in the workflow yet ----

  #fresh(kind: string): NodeDoc {
    let n = 2;
    while (this.doc.some((x) => x.id === `${kind}-${n}`)) n++;
    return { id: `${kind}-${n}`, kind, title: KINDS[kind]!.name, inputs: {} };
  }
  #typeOf(w: { from: string; out: string }) {
    const a = this.node(w.from);
    return a && kindOf(a).outputs.find((p) => p.id === w.out);
  }
  /** A new node that reads this output: nothing behind it yet. */
  #onto(kind: string, from: string, out: string, at: Point): Hand | null {
    const [a, o] = [this.node(from), this.#typeOf({ from, out })];
    const into = o && KINDS[kind]!.inputs.find((p) => p.type === o.type);
    if (!a || !o || !into) return null;
    const n = { ...this.#fresh(kind), inputs: { [into.id]: { from, out } } };
    return { kind: 'add', word: 'If added', what: `${n.title} on ${a.title} › ${o.name}`, doc: [...this.doc, n], at: { [n.id]: { x: Math.round(at.x), y: Math.round(at.y - this.handle) } }, node: n.id };
  }
  /** A node put into a wire: it reads what the wire carried and gives the wire's reader its own. A node of the workflow must be free there. */
  #between(n: NodeDoc, w: Wire, at: Point | null): Hand | null {
    const [a, b, t] = [this.node(w.from), this.node(w.to), this.#typeOf(w)?.type];
    // What a wire goes through is an input that reads another node, not a value of the node's own.
    const [into, gives] = [kindOf(n).inputs.find((p) => p.type === t && p.default === undefined && !p.optional), kindOf(n).outputs.find((p) => p.type === t)];
    if (!a || !b || !into || !gives) return null;
    const mine = this.doc.some((x) => x.id === n.id);
    if (mine) {
      const now = n.inputs[into.id];
      if ((now && 'from' in now) || reads(this.doc, a.id, n.id) || reads(this.doc, n.id, b.id)) return null;
    }
    const put: NodeDoc = { ...n, inputs: { ...n.inputs, [into.id]: { from: w.from, out: w.out } } };
    const doc = rebound(mine ? this.doc.map((x) => (x.id === n.id ? put : x)) : [...this.doc, put], b.id, w.port, { from: n.id, out: gives.id });
    return { kind: 'insert', word: 'If inserted', what: `${n.title} between ${a.title} and ${b.title}`, doc, at: this.#room(n.id, a.id, b.id, at), node: n.id };
  }
  /** Where a node put between two goes. Where there is no room, what comes after moves one column on. */
  #room(id: string, a: string, b: string, at: Point | null): Places {
    const [pa, pb] = [this.at[a], this.at[b]];
    if (!pa || !pb) return {};
    if (pb.x - pa.x >= 2 * PITCH) return at ? { [id]: { x: Math.round(at.x - WIDTH / 2), y: Math.round(at.y - this.handle) } } : {};
    const after = this.doc.filter((n) => n.id !== id && reads(this.doc, n.id, b)).map((n) => n.id);
    return { ...Object.fromEntries(after.flatMap((x) => (this.at[x] ? [[x, { x: this.at[x].x + PITCH, y: this.at[x].y }]] : []))), [id]: { ...pb } };
  }
  #open(menu: Omit<Menu, 'index'>) {
    this.leave();
    this.menu = { ...menu, index: 0 };
    this.hand = menu.rows[0]?.hand ?? null;
    this.#kick();
  }
  /** The kinds a node can be added of. */
  #kinds = () => Object.keys(KINDS).filter((k) => !KINDS[k]!.only);
  /** The kinds the library lists. */
  get library() {
    return Object.values(KINDS).filter((k) => k.inputs.length && !k.only);
  }
  /** A place beside a node where no other lies. */
  #beside(id: string): Point {
    const a = this.at[id] ?? { x: 0, y: 0 };
    const tall = this.handle + 130;
    const x = a.x + PITCH;
    const taken = (y: number) => this.doc.some((n) => { const q = this.at[n.id]; return !!q && Math.abs(q.x - x) < WIDTH + 24 && Math.abs(q.y - y) < tall; });
    for (let i = 0; i < 14; i++) { const y = a.y + (i % 2 ? 1 : -1) * Math.ceil(i / 2) * (tall + 16); if (!taken(y)) return { x, y: y + this.handle }; }
    return { x, y: a.y + this.handle };
  }
  /** A new node of this kind after the selected one: it reads the first thing that node gives which it takes. */
  #after(kind: string): Hand | null {
    const n = this.selected ? this.doc.find((x) => x.id === this.selected) : undefined;
    if (!n || !KINDS[kind]) return null;
    const out = kindOf(n).outputs.find((o) => KINDS[kind]!.inputs.some((p) => p.type === o.type));
    return out ? this.#onto(kind, n.id, out.id, this.#beside(n.id)) : null;
  }
  /** Whether a node of this kind can follow the selected one. */
  follows(kind: string): boolean {
    const n = this.selected ? this.doc.find((x) => x.id === this.selected) : undefined;
    return !!n && !!KINDS[kind] && kindOf(n).outputs.some((o) => KINDS[kind]!.inputs.some((p) => p.type === o.type));
  }
  /** A row of the library rested on: the graph with that node after the selected one. */
  offerAfter(kind: string): boolean {
    const hand = this.#after(kind);
    if (!hand) return false;
    this.leave();
    this.hand = hand;
    this.#kick();
    return true;
  }
  /** A row of the library pressed: the node is added after the selected one, where it can follow. */
  addAfter(kind: string): boolean {
    const hand = this.hand?.kind === 'add' && !this.menu && this.hand.node?.startsWith(`${kind}-`) ? this.hand : this.#after(kind);
    if (!hand) return false;
    this.#commit(hand.doc, hand.what, hand.at, hand.node);
    return true;
  }
  /** A wire let go of over nothing: the nodes that take what it carries. */
  openFits(from: string, out: string, screen: Point, at: Point) {
    const o = this.#typeOf({ from, out });
    if (!o) return;
    const rows = this.#kinds().flatMap((kind): Row[] => { const hand = this.#onto(kind, from, out, at); return hand ? [{ id: kind, name: KINDS[kind]!.name, kind, hand }] : []; });
    if (o.type === 'image') rows.push({ id: 'teach', name: 'A model taught from this', says: 'Learns here what a good part looks like', act: () => this.openTeach(from, out) });
    // What says Yes or No can also be a check of the outcome.
    for (const n of this.doc.filter((x) => x.rules)) {
      const hand = this.#wire(from, out, n.id, 'new');
      if (hand) rows.push({ id: `check:${n.id}`, name: `${n.title}, as a check`, kind: n.kind, hand: { ...hand, kind: 'rule', wire: undefined, node: n.id } });
    }
    this.#open({ title: `Nodes that take ${this.node(from)!.title} › ${o.name}`, none: `No node here takes ${o.name.toLowerCase()}.`, side: 'beside', ...screen, rows });
  }
  /** A wire asked what may go into it. */
  openBetween(w: Wire, screen: Point, at: Point) {
    const [a, b] = [this.node(w.from), this.node(w.to)];
    if (!a || !b) return;
    const rows = this.#kinds().flatMap((kind): Row[] => { const hand = this.#between(this.#fresh(kind), w, at); return hand ? [{ id: kind, name: KINDS[kind]!.name, kind, hand }] : []; });
    this.#open({ title: `Between ${a.title} and ${b.title}`, none: 'No node here goes into this wire.', side: 'below', ...screen, rows });
  }
  /** Another row of the list is highlighted: the graph shows that one. */
  highlight(index: number) {
    const row = this.menu?.rows[index];
    if (!this.menu || !row || index === this.menu.index) return;
    this.menu = { ...this.menu, index };
    this.hand = row.hand ?? null;
    this.#kick();
  }
  /** The highlighted row is chosen. */
  take() {
    const row = this.menu?.rows[this.menu.index];
    if (!row) return;
    if (!row.act) { this.keep(); return; }
    this.menu = null;
    this.hand = null;
    row.act();
  }

  // ---- what a check means, and what a person says ----

  /** A check of an outcome is asked about: another class, the other answer, another place, or none. Each row is the workflow as it would be. */
  openRule(node: string, port: string, screen: Point) {
    const n = this.doc.find((x) => x.id === node);
    const i = n?.rules?.findIndex((r) => r.port === port) ?? -1;
    const from = n?.inputs[port];
    if (!n?.rules || i < 0 || !from || !('from' in from)) return;
    const rule = n.rules[i]!;
    const source = this.node(from.from)?.title ?? from.from;
    const is = (r: Rule) => `${source} is ${r.when ? 'Yes' : 'No'}`;
    const as = (rules: Rule[], what: string, inputs = n.inputs): Hand => ({ kind: 'rule', word: 'Preview', what: `${n.title} · ${what}`, doc: this.doc.map((x) => (x.id === n.id ? { ...n, rules, inputs } : x)), node: n.id });
    const put = (r: Rule) => n.rules!.map((x) => (x === rule ? r : x));
    const moved = (by: number) => { const rules = [...n.rules!]; rules.splice(i, 1); rules.splice(i + by, 0, rule); return rules; };
    const { [port]: _, ...rest } = n.inputs;
    const rows: Row[] = [
      ...LABELS.filter((l) => l.id !== rule.cls).map((l): Row => ({ id: `class:${l.id}`, name: l.name, dot: l.color, hand: as(put({ ...rule, cls: l.id }), `${is(rule)}: ${l.name}, was ${say(rule.cls)}`) })),
      { id: 'when', name: `When it is ${rule.when ? 'No' : 'Yes'} instead`, hand: as(put({ ...rule, when: !rule.when }), `${is({ ...rule, when: !rule.when })}: ${say(rule.cls)}, was when ${rule.when ? 'Yes' : 'No'}`) },
      ...(i > 0 ? [{ id: 'up', name: 'Asked earlier', hand: as(moved(-1), `${is(rule)} is asked earlier`) }] : []),
      ...(i < n.rules.length - 1 ? [{ id: 'down', name: 'Asked later', hand: as(moved(1), `${is(rule)} is asked later`) }] : []),
      { id: 'remove', name: 'Not a check any more', hand: as(n.rules.filter((x) => x !== rule), `${is(rule)} is no check any more`, rest) },
    ];
    this.#open({ title: `${is(rule)}: ${say(rule.cls)}`, none: '', side: 'here', plain: true, ...screen, rows });
  }
  /** What a row of such a list would do over the dataset, measured against the labels. */
  effectOf(row: Row): { fixed: number; broken: number; differ: number } | null {
    void this.#rev;
    if (!row.hand) return null;
    const told = { fixed: 0, broken: 0, differ: 0 };
    for (const s of SAMPLES) {
      const [now, was] = [this.#sums.get(docKey(row.hand.doc) + s), this.#sums.get(docKey(this.doc) + s)];
      if (!now || !was) return null;
      const [a, b] = [verdict(now, this.labels[s]), verdict(was, this.labels[s])];
      if (a === 'right' && b !== 'right') told.fixed++;
      if (b === 'right' && a !== 'right') told.broken++;
      if (now.some((v, i) => v !== was[i])) told.differ++;
    }
    return told;
  }
  /** The label of a picture is asked about: a person says what the part is. What the workflow says is offered first, never taken by itself. */
  openLabel(sample: string, screen: Point) {
    const now = this.labels[sample];
    const says = this.#sums.get(docKey(this.doc) + sample)?.at(-1);
    const row = (l: Label, name = l.name): Row => ({ id: l.id, name, dot: l.color, act: () => this.relabel(sample, l.id) });
    const agreed = typeof says === 'string' && says !== now ? classOf(says) : undefined;
    const rows: Row[] = [
      ...(agreed ? [row(agreed, `${agreed.name}, as the workflow says`)] : []),
      ...LABELS.filter((l) => l.id !== now && l !== agreed).map((l) => row(l)),
      ...(now ? [{ id: 'none', name: 'No label', act: () => this.relabel(sample, null) }] : []),
    ];
    this.#open({ title: `${nameOf(sample)} is ${now ? `labelled ${say(now)}` : 'not labelled'}`, none: '', side: 'here', plain: true, ...screen, rows });
  }
  /** Several pictures are said to be something at once: one step. */
  relabelMany(to: Record<string, string | null>, what: string) {
    const labels = { ...this.labels };
    for (const [s, cls] of Object.entries(to)) { if (cls) labels[s] = cls; else delete labels[s]; }
    if (JSON.stringify(labels) !== JSON.stringify(this.labels)) this.#commit(this.doc, what, undefined, undefined, labels);
  }
  /** What an output of a node gives on a picture, under the workflow as it is kept, if that was computed. */
  valueOn(sample: string, node: string, out: string): Value | undefined {
    void this.#rev;
    return this.#cache.look(keys(this.doc, sample).get(node))?.outputs?.[out];
  }
  relabel(sample: string, cls: string | null) {
    const now = this.labels[sample];
    if ((now ?? null) === cls) return;
    const { [sample]: _, ...rest } = this.labels;
    this.#commit(this.doc, `${nameOf(sample)} ${cls ? `labelled ${say(cls)}` : 'has no label'}${now ? `, was ${say(now)}` : ''}`, undefined, undefined, cls ? { ...rest, [sample]: cls } : rest);
  }
  closeMenu() {
    if (!this.menu) return;
    this.menu = null;
    this.hand = null;
    this.#kick();
  }
  /** What a row would give, before it is highlighted: its own answer, and what the workflow gives to the outside with it. */
  rowOf(row: Row): { told: Told | undefined; main: Port | undefined; first: Port | undefined; outs: Delta[] | null } {
    void this.#rev;
    const hand = row.hand!;
    const k = keys(hand.doc, this.sample);
    const n = hand.doc.find((x) => x.id === hand.node)!;
    const outs = kindOf(n).outputs;
    const done = hand.doc.every((x) => this.#cache.look(k.get(x.id)));
    return {
      told: this.#cache.look(k.get(n.id)),
      main: outs.find((p) => p.type === 'image') ?? outs.find((p) => p.type === 'blobs'),
      first: outs.find((p) => p.type === 'int' || p.type === 'bool' || p.type === 'class'),
      outs: !done ? null : PUBLISHED.flatMap((p): Delta[] => {
        const [a, b] = [this.#cache.look(this.keptKeys.get(p.node))?.outputs?.[p.out], this.#cache.look(k.get(p.node))?.outputs?.[p.out]];
        return same(a, b) ? [] : [{ name: p.name, from: say(a ?? null, p), to: say(b ?? null, p) }];
      }),
    };
  }
  /** A node is picked up to be carried over the graph. */
  lift(kind: string, node?: string) {
    this.leave();
    this.carry = { kind, node };
  }
  setDown() {
    this.carry = null;
  }
  #carried(): NodeDoc | undefined {
    return this.carry?.node ? this.doc.find((n) => n.id === this.carry!.node) : this.carry ? this.#fresh(this.carry.kind) : undefined;
  }
  /** Whether what is carried may go into this wire. */
  takes(w: Wire): boolean {
    const n = this.#carried();
    return !!n && !!this.#between(n, w, null);
  }
  /** What is carried rests on a wire it may go into. */
  into(w: Wire, at: Point) {
    const n = this.#carried();
    const hand = n && this.#between(n, w, this.carry?.node ? null : at);
    if (!hand) return;
    this.hand = hand;
    this.#kick();
  }
  /**
   * A new node where the hand has it, by its top left corner, with the wires the hand found beside it:
   * what it would read and what would read it. '·' in a wire is the node itself.
   */
  beside(kind: string, at: Point, wires: Wire[]): Hand | null {
    if (!KINDS[kind]) return null;
    let n = this.#fresh(kind);
    for (const w of wires) if (w.to === '·') n = { ...n, inputs: { ...n.inputs, [w.port]: { from: w.from, out: w.out } } };
    let doc: Doc = [...this.doc, n];
    for (const w of wires) if (w.from === '·') doc = bind(doc, w.to, w.port, { from: n.id, out: w.out });
    const read = wires.find((w) => w.to === '·');
    const [a, o] = [read && this.node(read.from), read && this.#typeOf(read)];
    const fed = wires.find((w) => w.from === '·');
    const b = fed && this.node(fed.to);
    const what = a && o ? `${n.title} on ${a.title} › ${o.name}${b ? `, into ${b.title}` : ''}` : b ? `${n.title} into ${b.title}` : `${n.title} added`;
    return { kind: 'add', word: 'If added', what, doc, at: { [n.id]: { x: Math.round(at.x), y: Math.round(at.y) } }, node: n.id };
  }
  /** What the hand would do, shown before it lets go. */
  propose(hand: Hand) {
    this.hand = hand;
    this.#kick();
  }
  /** A new node set down where there is no wire: it reads nothing yet. */
  place(kind: string, at: Point) {
    const n = this.#fresh(kind);
    this.#commit([...this.doc, n], `${n.title} added`, { [n.id]: { x: Math.round(at.x - WIDTH / 2), y: Math.round(at.y - 15) } }, n.id);
  }
  set(node: string, port: string, value: number | boolean) {
    this.hold(node, port, value);
    this.keep();
  }
  connect(from: string, out: string, to: string, port: string) {
    const hand = this.#wire(from, out, to, port);
    if (hand) this.#commit(hand.doc, hand.what);
  }
  #commit(doc: Doc, what: string, to?: Places, select?: string, labels?: Labels) {
    const at = to && { from: Object.fromEntries(Object.keys(to).flatMap((id) => (this.at[id] ? [[id, this.at[id]]] : []))), to };
    this.past = [...this.past, { doc: this.doc, what, at, labels: this.labels }];
    this.future = [];
    this.prior = { doc: this.doc, what, as: 'Kept', then: at?.from, labels: this.labels };
    this.doc = doc;
    if (labels) this.labels = labels;
    this.#untaught();
    if (to) this.at = { ...this.at, ...to };
    if (select) this.selected = select;
    this.hand = null;
    this.menu = null;
    this.said = `Kept: ${what}`;
    this.#kick();
    void this.#probe();
  }
  undo = () => {
    const last = this.past.at(-1);
    if (!last) return;
    this.future = [...this.future, { doc: this.doc, what: last.what, at: last.at, labels: this.labels }];
    this.past = this.past.slice(0, -1);
    this.prior = { doc: this.doc, what: last.what, as: 'Undone', then: last.at?.to, labels: this.labels };
    this.doc = last.doc;
    this.labels = last.labels;
    this.#untaught();
    if (last.at) this.at = { ...this.at, ...last.at.from };
    if (this.selected && !last.doc.some((n) => n.id === this.selected)) this.selected = null;
    this.hand = null;
    this.menu = null;
    this.said = `Undone: ${last.what}`;
    this.#kick();
    void this.#probe();
  };
  redo = () => {
    const next = this.future.at(-1);
    if (!next) return;
    this.past = [...this.past, { doc: this.doc, what: next.what, at: next.at, labels: this.labels }];
    this.future = this.future.slice(0, -1);
    this.prior = { doc: this.doc, what: next.what, as: 'Done again', then: next.at?.from, labels: this.labels };
    this.doc = next.doc;
    this.labels = next.labels;
    this.#untaught();
    if (next.at) this.at = { ...this.at, ...next.at.to };
    this.hand = null;
    this.menu = null;
    this.said = `Again: ${next.what}`;
    this.#kick();
    void this.#probe();
  };
  /** The workflow or a label became another one while a model was asked for: it is asked for anew, with what the output gives now. */
  #untaught() {
    const t = this.teach;
    if (!t) return;
    this.#teaching++;
    this.teach = this.doc.some((n) => n.id === t.node) ? { ...t, state: 'ask', done: 0, all: 0, far: {}, model: undefined } : null;
  }
  /** The marks of the last change go. */
  settle() {
    this.prior = null;
  }
  show(sample: string) {
    if (sample === this.sample) return;
    this.sample = sample;
    this.#kick();
    void this.#probe();
  }
  pace(ms: number) {
    this.delay = ms;
    this.#kick();
  }
  move(to: ReadonlyMap<string, Point>) {
    this.at = { ...this.at, ...Object.fromEntries(to) };
  }

  /** The pointer rests on a value: after a moment it is looked at, until the pointer leaves. */
  rest(node: string, out: string, on: Element, now = false) {
    clearTimeout(this.#rest);
    this.#rest = window.setTimeout(() => (this.peek = { node, out, at: on.getBoundingClientRect() }), now ? 0 : 120);
  }
  leave() {
    clearTimeout(this.#rest);
    this.peek = null;
  }
  togglePin() {
    this.pin = this.pin ? null : this.shown && { node: this.shown.node, out: this.shown.out };
  }

  // ---- a model taught from an output ----

  /** A model is to be taught from what an output gives over the dataset. Nothing is taught yet: first it is seen what the model would see. */
  openTeach(node: string, out: string, again?: string) {
    const n = this.doc.find((x) => x.id === node);
    const p = n && kindOf(n).outputs.find((x) => x.id === out);
    if (!n || !p || p.type !== 'image') return;
    this.unask();
    this.leave();
    this.menu = null;
    this.hand = null;
    this.#teaching++;
    this.teach = { node, out, name: `${n.title} › ${p.name}`, again, state: 'ask', done: 0, all: 0, far: {}, own: null, others: null, check: false, most: 0 };
    this.#kick();
  }
  /** The class a model learns the look of: the one that accepts a part. */
  get wanted(): Label | undefined {
    return LABELS.find((l) => l.accepts);
  }
  /** What the output gives on each picture of the dataset, under the workflow as it is kept, and what a model would do with it. */
  get lessons(): Lesson[] {
    void this.#rev;
    const t = this.teach;
    if (!t) return [];
    return SAMPLES.map((sample): Lesson => {
      const told = this.#cache.look(keys(this.doc, sample).get(t.node));
      const v = told?.outputs?.[t.out];
      const label = this.label(sample);
      const value = isImg(v) ? v : undefined;
      if (!value) return { sample, label, value, role: 'none', why: told ? this.why(told, 'plain') || 'Nothing here' : 'Waiting' };
      if (this.parts[sample] === 'test') return { sample, label, value, role: 'none', why: 'Kept for the test' };
      return { sample, label, value, role: !label ? 'none' : label.accepts ? 'learn' : 'check', why: label ? '' : 'Not labelled' };
    });
  }
  /** Teaches it: with the pictures of the wanted class, then asks it about every other one. Counted in pictures. */
  async startTeach() {
    const t = this.teach;
    if (!t || t.state === 'teaching') return;
    const token = ++this.#teaching;
    const alive = () => token === this.#teaching && !!this.teach;
    const lessons = this.lessons;
    const own = lessons.filter((l) => l.role === 'learn');
    const rest = lessons.filter((l) => l.role === 'check');
    if (!own.length) return;
    this.hand = null;
    const far: Record<string, number | null> = {};
    const step = async () => { this.teach = { ...this.teach!, far: { ...far }, done: this.teach!.done + 1 }; await sleep(Math.max(this.delay, 110)); };
    this.teach = { ...t, state: 'teaching', done: 0, all: own.length + rest.length, far, model: undefined };
    // How far a part of its own kind is that it has not seen: each asked of a model taught without it.
    for (const l of own) {
      const others = own.filter((x) => x !== l).map((x) => x.value!);
      far[l.sample] = others.length ? differs(learn('', '', others), l.value!).far : null;
      await step();
      if (!alive()) return;
    }
    const model = learn('', '', own.map((l) => l.value!), own.map((l) => l.sample), this.#saw(this.doc, t.node, t.out, own.map((l) => l.sample)));
    for (const l of rest) {
      far[l.sample] = differs(model, l.value!).far;
      await step();
      if (!alive()) return;
    }
    // It has a number once it is taught, and no number is given twice.
    const n = ++this.#models;
    const id = (model.id = `m${String(n).padStart(4, '0')}`);
    model.title = t.again ? (this.node(t.again)?.title ?? `Model ${n}`) : `Model ${n}`;
    MODELS.set(id, model);
    const held = own.map((l) => far[l.sample]).filter((v) => v !== null && v !== undefined) as number[];
    const [a, b] = [held.length ? Math.max(...held) : null, rest.length ? Math.min(...rest.map((l) => far[l.sample]!)) : null];
    const tells = a !== null && b !== null && a < b;
    Object.assign(model, { from: t.name, src: { node: t.node, out: t.out }, own: a, others: b });
    this.teach = { ...this.teach!, state: 'taught', model: id, far, own: a, others: b, check: tells && !t.again && this.doc.some((x) => x.rules), most: tells ? Math.floor((a + b) / 2) : (a ?? 0) };
    this.#offerTaught();
  }
  stopTeach() {
    if (this.teach?.state !== 'teaching') return;
    this.#teaching++;
    this.teach = { ...this.teach, state: 'ask', done: 0, all: 0, far: {} };
  }
  /** A name for what an output gave on some pictures: another name, other pictures. */
  #saw = (doc: Doc, node: string, out: string, on: string[]) => on.map((s) => `${keys(doc, s).get(node)}.${out}`).join('\n');
  /** Whether a model node reads other pictures now than its model was taught with. */
  outdated(id: string): boolean {
    const n = this.drawn.find((x) => x.id === id);
    const m = n?.model ? MODELS.get(n.model) : undefined;
    const from = n?.inputs.image;
    if (!n || !m || !from || !('from' in from)) return false;
    return this.#saw(this.drawn, from.from, from.out, m.on) !== m.saw;
  }
  modelOf = (id: string) => MODELS.get(this.node(id)?.model ?? '');
  /** How tall a node is drawn, about. */
  #tall(id: string): number {
    const n = this.node(id);
    if (!n) return 0;
    const k = kindOf(n);
    return 40 + (this.main(id) ? 150 : 0) + 22 * (k.inputs.length + k.outputs.length) + (n.rules ? 90 : 0);
  }
  /** A free place in a column, at this height or the next below it. */
  #spot(x: number, y: number, tall: number): Point {
    const column = Object.entries(this.at).filter(([id, p]) => Math.abs(p.x - x) < PITCH / 2 && this.doc.some((n) => n.id === id)).sort((a, b) => a[1].y - b[1].y);
    for (const [id, p] of column) if (p.y < y + tall + 30 && p.y + this.#tall(id) + 30 > y) y = p.y + this.#tall(id) + 50;
    return { x, y };
  }
  /** What was taught is in the hand as the workflow would be with it: a node that asks the model, and, if wanted, a check of the outcome made of it. */
  #offerTaught() {
    const t = this.teach;
    const m = t?.model ? MODELS.get(t.model) : undefined;
    const src = t && this.doc.find((n) => n.id === t.node);
    if (!t || t.state !== 'taught' || !m || !src) return;
    if (t.again) {
      this.hand = { kind: 'add', word: 'Preview', what: `${m.title} taught again from ${t.name}`, doc: this.doc.map((n) => (n.id === t.again ? { ...n, model: m.id } : n)), node: t.again };
      this.#kick();
      return;
    }
    const node: NodeDoc = { id: m.id, kind: 'model', title: m.title, inputs: { image: { from: t.node, out: t.out } }, model: m.id };
    const from = this.at[t.node] ?? { x: 0, y: 0 };
    const at: Places = { [node.id]: this.#spot(from.x + PITCH, from.y, 240) };
    let doc: Doc = [...this.doc, node];
    let what = `${m.title} taught from ${t.name}`;
    const outcome = this.doc.find((n) => n.rules);
    if (t.check && outcome) {
      const near: NodeDoc = { id: `${m.id}-near`, kind: 'range', title: `Like ${this.wanted?.name ?? 'those'}`, inputs: { value: { from: node.id, out: 'far' }, least: { const: 0 }, most: { const: t.most } } };
      doc = bind([...doc, near], outcome.id, 'new', { from: near.id, out: 'ok' });
      at[near.id] = this.#spot(at[node.id]!.x + PITCH, at[node.id]!.y + 60, 130);
      what += `, and more than ${t.most} is ${say('bad')}`;
    }
    this.hand = { kind: 'add', word: 'If added', what, doc, at, node: node.id };
    this.#kick();
  }
  /** Whether what was taught also becomes a check, and from where on a picture is too far. */
  teachCheck(check: boolean, most = this.teach?.most ?? 0) {
    if (this.teach?.state !== 'taught') return;
    this.teach = { ...this.teach, check, most };
    this.#offerTaught();
  }
  /** The model and what was made of it become part of the workflow: one step. */
  keepTaught() {
    if (this.teach?.state !== 'taught') return;
    this.#offerTaught();
    const hand = this.hand;
    this.teach = null;
    if (hand) this.#commit(hand.doc, hand.what, hand.at, hand.node);
  }
  /** Whether a model that is not in the workflow can go into it: what it was taught from is still there. */
  usable(id: string): boolean {
    const m = MODELS.get(id);
    return !!m?.src && !this.doc.some((n) => n.model === id) && !!this.#typeOf({ from: m.src.node, out: m.src.out });
  }
  /** A model that was taught and left: its node reads what it was taught from. One step. */
  useModel(id: string) {
    const m = MODELS.get(id);
    if (!m?.src || !this.usable(id)) return;
    this.closeTeach();
    const from = this.at[m.src.node] ?? { x: 0, y: 0 };
    const node: NodeDoc = { id: m.id, kind: 'model', title: m.title, inputs: { image: { from: m.src.node, out: m.src.out } }, model: m.id };
    this.#commit([...this.doc, node], `${m.title} taught from ${m.from ?? 'a picture'}, into the workflow`, { [node.id]: this.#spot(from.x + PITCH, from.y, 240) }, node.id);
  }
  closeTeach() {
    if (!this.teach) return;
    this.#teaching++;
    const offered = this.teach.state === 'taught';
    this.teach = null;
    if (offered) { this.hand = null; this.#kick(); }
  }

  // ---- what moves an output ----

  /** Asks which values before an output change it, on this picture. Outputs that are pictures are looked at, not asked. */
  ask(node: string, out: string) {
    this.closeTeach();
    const n = this.doc.find((x) => x.id === node);
    const p = n && kindOf(n).outputs.find((x) => x.id === out);
    if (!n || !p || p.type === 'image') return;
    this.#ranked = null;
    this.moves = { node, out, name: `${n.title} › ${p.name}`, now: '', rows: null, done: 0, all: 0 };
    void this.#probe();
  }
  unask() {
    this.#probing++;
    this.moves = null;
  }
  /** Tries each value across its range and looks for the nearest place at which the output is another one. */
  async #probe() {
    const token = ++this.#probing;
    const m = this.moves;
    if (!m || !this.ready) return;
    const { doc, sample } = this;
    if (!doc.some((n) => n.id === m.node)) { this.moves = null; return; }
    const alive = () => token === this.#probing;
    // What the output reads, itself included, the nearest first.
    const before = order(doc).filter((n) => reads(doc, m.node, n.id)).reverse();
    const ids = new Set(before.map((n) => n.id));
    const named = PUBLISHED.find((p) => p.node === m.node && p.out === m.out);
    const tell = (v: number | boolean | string | null) => say(v, named);
    const store: Store = { get: (k) => this.#tried.get(k) ?? this.#cache.look(k), set: (k, t) => this.#tried.set(k, t) };
    const at = (d: Doc): number | boolean | string | null => {
      const k = keys(d, sample);
      for (const x of order(d)) if (ids.has(x.id)) runNode(x, k.get(x.id)!, k, store, () => this.#pictures.get(sample)!);
      const v = store.get(k.get(m.node)!)?.outputs?.[m.out];
      return v === undefined || isImg(v) ? null : isBlobs(v) ? v.length : v;
    };
    let last = performance.now();
    const breathe = async () => { if (performance.now() - last > 9) { await sleep(0); last = performance.now(); } };
    const values = before.flatMap((n) => kindOf(n).inputs.flatMap((p) => {
      const b = bound(n, p);
      if (!b || !('const' in b) || (typeof b.const === 'number' && (p.min === undefined || p.max === undefined))) return [];
      return [{ n, p, c: b.const }];
    }));
    const base = at(doc);
    const rows: Move[] = [];
    this.moves = { ...m, now: tell(base), done: 0, all: values.length };
    for (const { n, p, c } of values) {
      const row: Move = { id: `${n.id}.${p.id}`, node: n.id, title: n.title, port: p, value: c, samples: [], margin: Infinity };
      if (typeof c === 'boolean') {
        const other = at(rebound(doc, n.id, p.id, { const: !c }));
        if (other !== base) { row.flip = tell(other); row.margin = 0; }
      } else {
        const [lo, hi, st] = [p.min!, p.max!, p.step ?? 1];
        const snap = (v: number) => Math.min(hi, Math.max(lo, lo + Math.round((v - lo) / st) * st));
        const seen = new Map<number, number | boolean | string | null>([[c, base]]);
        const tryAt = async (v: number) => {
          if (!seen.has(v)) { seen.set(v, at(rebound(doc, n.id, p.id, { const: v }))); await breathe(); }
          return seen.get(v)!;
        };
        for (const v of [...Array.from({ length: 13 }, (_, i) => snap(lo + ((hi - lo) * i) / 12)), snap(c - st), snap(c + st)]) { await tryAt(v); if (!alive()) return; }
        // Between the last value that gives the same and the first that does not, halved until they are neighbours.
        const edge = async (dir: 1 | -1) => {
          const tried = [...seen.keys()].filter((v) => (v - c) * dir > 0).sort((a, b) => (a - b) * dir);
          let out = tried.find((v) => seen.get(v) !== base);
          if (out === undefined) return undefined;
          let near = [c, ...tried].filter((v) => (out! - v) * dir > 0).at(-1)!;
          while (Math.abs(out - near) > st) {
            const mid = snap((near + out) / 2);
            if (mid === near || mid === out) break;
            if ((await tryAt(mid)) === base) near = mid; else out = mid;
            if (!alive()) return undefined;
          }
          return { at: out, out: tell(seen.get(out)!) };
        };
        row.below = await edge(-1);
        if (!alive()) return;
        row.above = await edge(1);
        if (!alive()) return;
        row.samples = [...seen].sort((a, b) => a[0] - b[0]).map(([v, o]) => ({ v, out: tell(o), same: o === base }));
        row.margin = Math.min(...[row.below, row.above].map((e) => (e ? Math.abs(e.at - c) / Math.max(Math.abs(c), st) : Infinity)));
      }
      rows.push(row);
      this.moves = { ...this.moves!, done: rows.length };
      await breathe();
      if (!alive()) return;
    }
    // Ranked once, the nearest first. Asked again after a change, the rows stay where they are.
    this.#ranked ??= [...rows].sort((a, b) => a.margin - b.margin).map((r) => r.id);
    const rank = (r: Move) => { const i = this.#ranked!.indexOf(r.id); return i < 0 ? this.#ranked!.length : i; };
    this.moves = { ...this.moves!, now: tell(base), rows: rows.sort((a, b) => rank(a) - rank(b)), done: rows.length };
  }

  // ---- the work, the hand's first ----

  #kick() {
    if (!this.ready) return;
    void this.#run(++this.#token);
  }
  async #run(token: number) {
    const live = () => token === this.#token;
    const docs = [this.hand?.doc, this.doc, this.prior?.doc].filter((d): d is Doc => !!d);
    // The rows of the list after what is looked at, before the other pictures.
    const rows = (this.menu?.rows ?? []).flatMap((r) => (r.hand ? [r.hand.doc] : [])).filter((d) => !docs.includes(d));
    const { sample, delay } = this;
    this.busy = true;
    for (const doc of [...docs, ...rows]) {
      const k = keys(doc, sample);
      const count = { ms: 0, ran: 0, reused: 0 };
      for (const n of order(doc)) {
        const r = runNode(n, k.get(n.id)!, k, this.#cache, () => this.#pictures.get(sample)!);
        if (doc === this.doc) this.#last.set(n.id, r.told);
        if (r.reused) { count.reused++; continue; }
        count.ran++;
        count.ms += r.told.ms;
        if (delay > 0 && n.kind !== 'picture') {
          await sleep(delay);
          if (!live()) return;
          count.ms += delay;
        }
        this.#rev++;
      }
      // What a change cost is said once; looking again at what is there costs nothing and says nothing new.
      if (doc === docs[0] && (count.ran > 0 || !this.work)) this.work = count;
    }
    this.#rev++;
    // A list of names says what each row does over the dataset: those are looked at on every picture as well.
    for (const doc of this.menu?.plain ? [...docs, ...rows] : docs) {
      for (const s of SAMPLES) {
        const at = docKey(doc) + s;
        if (this.#sums.has(at)) continue;
        await sleep(delay);
        if (!live()) return;
        const k = keys(doc, s);
        for (const n of order(doc)) runNode(n, k.get(n.id)!, k, this.#cache, () => this.#pictures.get(s)!);
        this.#sums.set(at, PUBLISHED.map((p) => (this.#cache.look(k.get(p.node))?.outputs?.[p.out] as Value | undefined) ?? null));
        this.#rev++;
      }
    }
    this.busy = false;
  }
}

const rebound = bind;
const shares = new WeakMap<Img, WeakMap<Img, number>>();
/** The part of the pixels in which two images differ. */
function share(a: Img, b: Img): number {
  let held = shares.get(a);
  if (!held) shares.set(a, (held = new WeakMap()));
  let s = held.get(b);
  if (s === undefined) {
    let n = 0;
    for (let i = 0; i < a.data.length; i++) if (a.data[i] !== b.data[i]) n++;
    s = n / a.data.length;
    held.set(b, s);
  }
  return s;
}

export const live = new Live();
export const labelOf = (sample: string) => live.label(sample);
export { KINDS };
