// The dataset as the redesigned Dataset Studio sees it. It is the same thing
// the live graph works with: the labels, the open workflow, the split and the
// taught models are those of `live`, so that a label accepted here is the one
// the graph is measured against. What is only this page's: which pictures and
// classes the dataset has (for trying an empty one), and suggestions that
// nobody accepted yet.
import { differs, isImg, learn, type Img, type Model } from '../live/engine';
import { LABELLED, LABELS, MISSING, SAMPLES, classOf, live, nameOf, say, type Label, type Part } from '../live/live.svelte';

export type Tab = 'setup' | 'label' | 'check' | 'train' | 'evaluate';
export const TABS: [Tab, string][] = [['setup', 'Set up'], ['label', 'Label'], ['check', 'Check'], ['train', 'Train'], ['evaluate', 'Evaluate']];
/** Where suggested labels come from. */
export type Source = 'workflow' | 'alike';
/** A label nobody accepted yet: what is suggested, how sure where the source can say, and the picture it was taken from. */
export interface Suggestion { cls: string; sure?: number; like?: string }
export type Show = 'all' | 'unlabelled' | 'suggested' | 'review' | `class:${string}`;
/** Something the dataset should not be left with, the gravest first. */
export interface Finding {
  id: string; grave: 1 | 2; title: string; says: string;
  pictures?: string[]; pairs?: { a: string; b: string; far: number }[];
  fixes: { label: string; main?: boolean; act: () => void }[];
}
const COLORS = ['#06b6d4', '#f97316', '#ec4899', '#84cc16', '#6366f1', '#14b8a6'];
/** As far as two pictures may be from each other and still look alike. */
const ALIKE = 9;

const models = new WeakMap<Img, Model>();
const fars = new WeakMap<Img, WeakMap<Img, number>>();
/** How far a picture is from another one: what a model taught with that one alone says of it. */
function far(from: Img, of: Img): number {
  let held = fars.get(from);
  if (!held) fars.set(from, (held = new WeakMap()));
  let d = held.get(of);
  if (d === undefined) {
    let m = models.get(from);
    if (!m) models.set(from, (m = learn('', '', [from])));
    held.set(of, (d = differs(m, of).far));
  }
  return d;
}

class Data {
  tab = $state<Tab>('label');
  /** Whether the dataset has its pictures: a new one has none. */
  filled = $state(true);
  /** The classes the dataset names. */
  classes = $state.raw<string[]>(LABELS.map((l) => l.id));
  /** The part of each class that is kept for the test when dividing. */
  share = $state(0.25);
  show = $state<Show>('all');
  source = $state<Source | null>(null);
  /** Suggest also where a person's label says something else. They are shown, never taken over by themselves. */
  also = $state(false);
  /** Only suggestions at least this sure. */
  floor = $state(0);
  /** Suggestions the person said no to on this page. */
  left = $state.raw<ReadonlySet<string>>(new Set());
  /** Pictures marked to be looked at again. */
  review = $state.raw<ReadonlySet<string>>(new Set());
  /** Findings a person said are meant to be so. */
  meant = $state.raw<ReadonlySet<string>>(new Set());
  said = $state('');
  #rev = $state(0);

  get samples(): string[] { return this.filled ? SAMPLES : []; }
  // Each time anew, so that what shows a class sees that it changed.
  get labels(): Label[] { void this.#rev; return this.classes.flatMap((id) => { const l = classOf(id); return l ? [{ ...l }] : []; }); }
  get unlabelled(): string[] { return this.samples.filter((s) => !live.labels[s]); }
  get divided(): boolean { return this.samples.some((s) => live.parts[s]); }
  part = (s: string): Part => live.parts[s] ?? 'train';
  of = (part: Part) => this.samples.filter((s) => this.part(s) === part);
  /** The steps before a dataset can be worked with, and whether each is done. Dividing can wait. */
  get steps(): { pictures: boolean; classes: boolean; divided: boolean } {
    return { pictures: this.samples.length > 0, classes: this.classes.length > 0, divided: this.divided };
  }
  /** What a tab has waiting, as the number on it. */
  waiting(tab: Tab): number {
    if (tab === 'setup') return Object.values(this.steps).filter((done) => !done).length;
    if (tab === 'label') return this.unlabelled.length;
    if (tab === 'check') return this.findings.length;
    return 0;
  }

  // ---- set up ----

  /** A dataset as it is when it was just made: no picture, no class, nothing divided, nothing labelled. */
  empty() {
    live.relabelMany(Object.fromEntries(SAMPLES.map((s) => [s, null])), 'A new dataset: no label yet');
    live.parts = {};
    this.filled = false;
    this.classes = [];
    this.source = null;
    this.show = 'all';
    this.left = this.review = this.meant = new Set();
    this.tab = 'setup';
    this.said = 'A new dataset. Nothing was written: the example is as it was.';
  }
  /** The example as its file has it. */
  example() {
    this.filled = true;
    this.classes = LABELS.slice(0, 4).map((l) => l.id);
    live.relabelMany({ ...Object.fromEntries(SAMPLES.map((s) => [s, null])), ...LABELLED }, 'The labels of the example');
    live.parts = {};
    this.source = null;
    this.said = 'The example as its file has it.';
  }
  fill() {
    this.filled = true;
    this.said = `${SAMPLES.length} pictures added.`;
  }
  name(text: string): boolean {
    const name = text.trim();
    if (!name) return false;
    const known = LABELS.find((l) => l.name.toLowerCase() === name.toLowerCase());
    if (known && this.classes.includes(known.id)) { this.said = `${known.name} is there already.`; return false; }
    // The first class that is named is the one that accepts a part, until a person says otherwise.
    const label = known ?? { id: name.toLowerCase().replace(/[^a-z0-9]+/g, '_'), name, color: COLORS[LABELS.length % COLORS.length]!, accepts: !this.labels.some((l) => l.accepts) && this.classes.length === 0 };
    if (!known) LABELS.push(label);
    this.classes = [...this.classes, label.id];
    return true;
  }
  unname(id: string) {
    const used = this.samples.filter((s) => live.labels[s] === id).length;
    if (used) { this.said = `${used} ${used === 1 ? 'picture is' : 'pictures are'} labelled ${say(id)}: say what they are first.`; return; }
    this.classes = this.classes.filter((c) => c !== id);
  }
  /** Whether a part of this class is one that is accepted. */
  accepts(id: string, on: boolean) {
    const l = classOf(id);
    if (!l) return;
    l.accepts = on;
    this.#rev++;
  }
  /** How the pictures would be divided: of each class the same part is kept for the test, never all of it. */
  dividing(share = this.share): Record<string, Part> {
    const out: Record<string, Part> = {};
    const groups = new Map<string, string[]>();
    for (const s of this.samples) groups.set(live.labels[s] ?? '', [...(groups.get(live.labels[s] ?? '') ?? []), s]);
    for (const of of groups.values()) {
      const kept = Math.min(of.length - 1, Math.round(of.length * share));
      of.forEach((s, i) => (out[s] = i >= of.length - kept ? 'test' : 'train'));
    }
    return out;
  }
  divide() {
    live.parts = this.dividing();
    const n = this.of('test').length;
    this.said = `${n} of ${this.samples.length} pictures are kept for the test.`;
  }
  undivide() {
    live.parts = {};
  }

  // ---- labels, by hand and suggested ----

  label(sample: string, cls: string | null) {
    live.relabel(sample, cls);
    if (this.review.has(sample)) this.mark(sample);
  }
  mark(sample: string) {
    const next = new Set(this.review);
    if (!next.delete(sample)) next.add(sample);
    this.review = next;
  }
  /** As what pictures are compared with each other: the part alone where the open workflow cuts it out, else the whole picture. */
  get seenAs(): { node: string; out: string; title: string } {
    const cut = live.doc.find((n) => n.kind === 'cut');
    return cut ? { node: cut.id, out: 'image', title: cut.title } : { node: 'picture', out: 'image', title: 'the whole picture' };
  }
  look(sample: string): Img | undefined {
    const v = live.valueOn(sample, this.seenAs.node, this.seenAs.out);
    return isImg(v) ? v : undefined;
  }
  /** What the open workflow says a picture is. */
  says(sample: string): string | null {
    const v = live.outcome(sample).now?.at(-1);
    return typeof v === 'string' && v ? v : null;
  }
  /** The labelled picture that looks most like this one. */
  nearest(sample: string): { like: string; far: number } | null {
    const x = this.look(sample);
    if (!x) return null;
    let best: { like: string; far: number } | null = null;
    for (const t of this.samples) {
      const y = t !== sample && live.labels[t] ? this.look(t) : undefined;
      if (!y) continue;
      const d = far(y, x);
      if (!best || d < best.far) best = { like: t, far: d };
    }
    return best;
  }
  #from(source: Source, sample: string): Suggestion | null {
    if (source === 'workflow') { const cls = this.says(sample); return cls ? { cls } : null; }
    const n = this.nearest(sample);
    return n ? { cls: live.labels[n.like]!, sure: 100 - n.far, like: n.like } : null;
  }
  /** What a source would suggest, for the pictures that are asked about. Nothing of it is a label. */
  suggested(source: Source, also = this.also): Record<string, Suggestion> {
    const out: Record<string, Suggestion> = {};
    for (const s of this.samples) {
      if (live.labels[s] && !also) continue;
      const sg = this.#from(source, s);
      if (sg && this.classes.includes(sg.cls) && sg.cls !== live.labels[s]) out[s] = sg;
    }
    return out;
  }
  get suggestions(): Record<string, Suggestion> {
    return this.source ? this.suggested(this.source) : {};
  }
  /** Whether a suggestion is one that accepting takes: sure enough, and not said no to. */
  taken = (s: string) => { const sg = this.suggestions[s]; return !!sg && (sg.sure ?? 100) >= this.floor && !this.left.has(s); };
  ask(source: Source | null) {
    this.source = source;
    this.left = new Set();
    this.floor = 0;
    if (source) this.show = 'suggested';
    else if (this.show === 'suggested') this.show = 'all';
  }
  no(sample: string) {
    const next = new Set(this.left);
    if (!next.delete(sample)) next.add(sample);
    this.left = next;
  }
  /** A person accepts what is suggested and not said no to: these become labels, in one step. */
  accept(only?: string) {
    const all = Object.entries(this.suggestions).filter(([s]) => (only ? s === only : this.taken(s)));
    if (!all.length) return;
    const from = this.source === 'workflow' ? 'the open workflow' : 'look-alikes';
    live.relabelMany(Object.fromEntries(all.map(([s, sg]) => [s, sg.cls])), all.length === 1 ? `${nameOf(all[0]![0])} labelled ${say(all[0]![1].cls)}, as ${from} suggested` : `${all.length} labels accepted from ${from}`);
    this.said = `${all.length} ${all.length === 1 ? 'label' : 'labels'} accepted.`;
    if (!only && !Object.keys(this.suggestions).length) this.ask(null);
  }
  meets(show: Show, s: string): boolean {
    if (show === 'all') return true;
    if (show === 'unlabelled') return !live.labels[s];
    if (show === 'suggested') return s in this.suggestions;
    if (show === 'review') return this.review.has(s);
    return live.labels[s] === show.slice(6);
  }

  // ---- what the dataset should not be left with ----

  /** Pairs of pictures that look alike and are labelled differently, the nearest first, and the nearest pair there is. */
  get alike(): { pairs: { a: string; b: string; far: number }[]; nearest: { a: string; b: string; far: number } | null } {
    const all: { a: string; b: string; far: number }[] = [];
    const of = this.samples.filter((s) => live.labels[s] && this.look(s));
    for (let i = 0; i < of.length; i++) for (let j = i + 1; j < of.length; j++) {
      const [a, b] = [of[i]!, of[j]!];
      if (live.labels[a] !== live.labels[b]) all.push({ a, b, far: Math.max(far(this.look(a)!, this.look(b)!), far(this.look(b)!, this.look(a)!)) });
    }
    all.sort((x, y) => x.far - y.far);
    return { pairs: all.filter((p) => p.far <= ALIKE && !this.meant.has(`alike:${p.a}:${p.b}`)), nearest: all[0] ?? null };
  }
  /** Pictures that are there twice, byte for byte. */
  get twice(): { a: string; b: string; far: number }[] {
    const seen = new Map<string, string>();
    const out: { a: string; b: string; far: number }[] = [];
    for (const s of this.samples) {
      const p = live.picture(s);
      if (!p) continue;
      let h = 2166136261;
      for (let i = 0; i < p.data.length; i += 7) h = Math.imul(h ^ p.data[i]!, 16777619);
      const key = `${p.w}x${p.h}:${h}`;
      const first = seen.get(key);
      if (first) out.push({ a: first, b: s, far: 0 }); else seen.set(key, s);
    }
    return out;
  }
  get findings(): Finding[] {
    const out: Finding[] = [];
    const go = (tab: Tab, show?: Show) => () => { this.tab = tab; if (show) this.show = show; };
    if (!this.samples.length) return out;
    if (MISSING.length && !this.meant.has('missing')) out.push({
      id: 'missing', grave: 2, title: `${MISSING.length === 1 ? 'One sample has' : `${MISSING.length} samples have`} no picture`,
      says: `The dataset file names ${MISSING.map(nameOf).join(', ')}, and no picture of it is there. It cannot be labelled, taught with or tested.`,
      fixes: [{ label: 'Take it out of the dataset', act: () => { this.meant = new Set([...this.meant, 'missing']); this.said = 'Taken out in this page only: nothing was written to the dataset file.'; } }],
    });
    const none = this.unlabelled;
    if (none.length) out.push({ id: 'unlabelled', grave: 2, title: `${none.length} ${none.length === 1 ? 'picture has' : 'pictures have'} no label`, says: 'They are not taught with and nothing can be measured on them.', pictures: none, fixes: [{ label: 'Label them', main: true, act: go('label', 'unlabelled') }] });
    for (const p of this.twice) out.push({ id: `twice:${p.a}:${p.b}`, grave: 2, title: 'A picture is there twice', says: 'The same picture twice counts twice, and in the test it would be one that was learned from.', pairs: [p], fixes: [] });
    const alike = this.alike.pairs;
    if (alike.length) out.push({
      id: 'alike', grave: 2, title: `${alike.length === 1 ? 'Two pictures look' : `${alike.length} pairs of pictures look`} alike and are labelled differently`,
      says: `Compared as ${this.seenAs.title} shows them. One label of a pair may be wrong, or the difference is one that cannot be seen here.`, pairs: alike,
      fixes: [{ label: alike.length === 1 ? 'Both are right' : 'All are right', act: () => (this.meant = new Set([...this.meant, ...alike.map((p) => `alike:${p.a}:${p.b}`)])) }],
    });
    const labelled = (id: string, of = this.samples) => of.filter((s) => live.labels[s] === id);
    for (const l of this.labels) {
      const n = labelled(l.id);
      if (n.length === 1) out.push({ id: `few:${l.id}`, grave: 1, title: `${l.name} has one picture`, says: 'One picture cannot be both learned from and tested with: what is said about this class rests on it alone.', pictures: n, fixes: [{ label: 'Add pictures', act: go('setup') }] });
      else if (!n.length && this.samples.length > none.length) out.push({ id: `no:${l.id}`, grave: 1, title: `Nothing is labelled ${l.name}`, says: 'A class without a picture can be neither learned nor tested.', fixes: [{ label: 'Label pictures', act: go('label') }] });
    }
    if (!this.divided) out.push({ id: 'undivided', grave: 1, title: 'Nothing is kept for the test', says: 'A result measured on pictures that were worked with says less than one on pictures that were kept away.', fixes: [{ label: 'Divide', main: true, act: go('setup') }] });
    else {
      const [test, train] = [this.of('test'), this.of('train')];
      const absent = this.labels.filter((l) => labelled(l.id).length > 0 && !labelled(l.id, test).length);
      if (absent.length) out.push({ id: 'test', grave: 1, title: `The test has no ${absent.map((l) => l.name).join(' and no ')} picture`, says: 'What the test cannot show, it cannot fail on either.', pictures: absent.flatMap((l) => labelled(l.id)), fixes: [{ label: 'Divide again', act: go('setup') }] });
      const own = this.labels.filter((l) => l.accepts).flatMap((l) => labelled(l.id, train));
      if (own.length < 2 && this.labels.some((l) => l.accepts)) out.push({ id: 'own', grave: 1, title: `${own.length ? 'One picture is' : 'No picture is'} left to learn a good part from`, says: 'A model that learns what a good part looks like needs several outside the test, or it cannot be said how far another good part would be.', pictures: own, fixes: [{ label: 'Divide again', act: go('setup') }] });
    }
    return out.sort((a, b) => b.grave - a.grave);
  }
  /** What was looked for and not found, each in a sentence. */
  get passed(): string[] {
    const out: string[] = [];
    if (!this.samples.length) return out;
    if (!MISSING.length) out.push('Every sample has its picture.');
    if (!this.unlabelled.length) out.push('Every picture has a label.');
    if (!this.twice.length) out.push('No picture is there twice.');
    const { pairs, nearest } = this.alike;
    if (!pairs.length) out.push(nearest ? `No two pictures that look alike are labelled differently. The nearest two are ${nameOf(nearest.a)} and ${nameOf(nearest.b)}, ${nearest.far} apart where ${ALIKE} would count as alike.` : 'No two labelled pictures could be compared yet.');
    if (this.labels.every((l) => this.samples.filter((s) => live.labels[s] === l.id).length > 1)) out.push('Every class has more than one picture.');
    return out;
  }
}

export const data = new Data();
