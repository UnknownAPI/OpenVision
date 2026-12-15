// Learning in the window: what is looked for, the page that is open, the
// tutorial one does. The texts, what a node is explained by and which steps
// are reached come from the backend (`ov_session::learn`).
import { untrack } from 'svelte';
import type { Copied } from '$lib/bindings/Copied';
import type { Found } from '$lib/bindings/Found';
import type { LearningKind } from '$lib/bindings/LearningKind';
import type { LearningView } from '$lib/bindings/LearningView';
import type { NodeHelp } from '$lib/bindings/NodeHelp';
import { toBackendError } from '$lib/backend/api';
import type { AppModel } from '$lib/state/app.svelte';
import type { Workbench } from '$lib/shell/workbench.svelte';

const RECENT = 'learn.recent';
/** The steps of a path that were looked at, by path. */
const VIEWED = 'learn.path.';

/** The parts of the Learning Center, and what each one lists. */
export const SECTIONS = [
  { id: 'paths', name: 'Learning paths', kinds: ['path'], about: 'Ordered steps towards one goal.' },
  { id: 'methods', name: 'Choosing a method', kinds: ['comparison'], about: 'Which algorithm suits which situation.' },
  { id: 'algorithms', name: 'Algorithms', kinds: ['node'], about: 'What each node does, its parameters and its limits.' },
  { id: 'concepts', name: 'Concepts and guides', kinds: ['concept', 'guide'], about: 'The terms of machine vision, and how the application is used.' },
  { id: 'demonstrations', name: 'Demonstrations', kinds: ['demonstration'], about: 'One parameter to change, computed by OpenVision nodes.' },
  { id: 'examples', name: 'Examples and tutorials', kinds: ['example', 'tutorial'], about: 'Complete workflows to open, run and study.' },
  { id: 'problems', name: 'Troubleshooting', kinds: ['problem'], about: 'What an error or a missing result means, and what to do.' },
] as const satisfies readonly { id: string; name: string; kinds: readonly LearningKind[]; about: string }[];
export type SectionId = (typeof SECTIONS)[number]['id'] | 'home';
export const sectionOf = (kind: LearningKind): SectionId => SECTIONS.find((s) => (s.kinds as readonly LearningKind[]).includes(kind))?.id ?? 'home';
/** Where the Learning Center stood, to go back to. */
export interface LearnStand {
  section: SectionId;
  page: string | null;
  query: string;
}
const START = 'learn.start';
/** The tutorial one does, the folder it is done in, the step one is at. */
const AT = 'learn.tutorial';

export interface Lesson {
  id: string;
  folder: string;
  at: number;
  /** Steps one went past without doing them. */
  skipped: number[];
}

const samePath = (a: string, b: string) => a.replaceAll('\\', '/').toLowerCase() === b.replaceAll('\\', '/').toLowerCase();
const folderOf = (file: string) => file.replaceAll('\\', '/').replace(/\/[^/]*$/, '');

export class LearnModel {
  query = $state('');
  kind = $state<LearningKind | null>(null);
  found = $state.raw<Found[]>([]);
  total = $state(0);
  /** Everything but the nodes, for the list of everything (Ctrl K). */
  index = $state.raw<Found[] | null>(null);
  page = $state.raw<LearningView | null>(null);
  problem = $state<string | null>(null);
  /** Beside a studio, which has no panel on the left. */
  beside = $state(false);
  lesson = $state.raw<Lesson | null>(null);
  /** Which steps hold in the document now; a step done stays behind one. */
  reached = $state.raw<boolean[]>([]);
  recent = $state.raw<Found[]>([]);
  /** The card on an empty graph. */
  start = $state(true);
  /** The Learning Center fills the window. */
  center = $state(false);
  /** The part of it one is in, when no page is open. */
  section = $state<SectionId>('home');
  /** Every node, for the list of algorithms; asked for once. */
  nodes = $state.raw<Found[] | null>(null);
  /** The learning paths with their steps; asked for once. */
  paths = $state.raw<LearningView[]>([]);
  /** Which steps of each path were looked at. */
  viewed = $state.raw<Record<string, string[]>>({});
  readonly #bench: Workbench;
  #before: string[] = [];
  #asked = 0;
  #seen = 0;
  #nodes = new Map<string, NodeHelp | null>();
  #codes = new Map<string, Found | null>();
  #known = $state(0);

  constructor(bench: Workbench) {
    this.#bench = bench;
    const { memory } = bench.shell;
    this.start = memory.get(START, true);
    const [id, folder, at, skipped = ''] = memory.get(AT, '').split('\n');
    if (id && folder) this.lesson = { id, folder, at: Number(at) || 0, skipped: skipped.split(',').filter(Boolean).map(Number) };
    $effect.root(() => {
      // Whatever a person does, however they do it: the document, its run, what
      // is looked at and what is saved say how far one is.
      $effect(() => {
        const { lesson } = this;
        const { doc, run, runsEnded, running, imageSelection, selectedNode } = this.bench.active;
        void [doc, run, runsEnded, imageSelection, selectedNode];
        if (lesson && !running) untrack(() => void this.#look());
      });
    });
  }

  get bench(): Workbench {
    return this.#bench;
  }

  // ---- Looking for something ------------------------------------------------

  async search(): Promise<void> {
    const mine = ++this.#asked;
    const text = this.query.trim();
    try {
      const answer = await this.#bench.backend.workbench({ op: 'learn', text, ...(this.kind ? { kind: this.kind } : {}) });
      if (mine !== this.#asked) return;
      this.found = answer.found;
      this.total = answer.total;
      this.problem = null;
      if (text === '' && this.kind === null) this.index = answer.found;
      if (this.recent.length === 0) this.#remembered();
    } catch (e) {
      if (mine === this.#asked) this.problem = toBackendError(e).message;
    }
  }
  async loadIndex(): Promise<void> {
    if (this.index) return;
    const answer = await this.#bench.backend.workbench({ op: 'learn' }).catch(() => null);
    this.index = answer?.found ?? [];
    this.#remembered();
  }
  #remembered(): void {
    const ids = this.#bench.shell.memory.get(RECENT, '').split('\n').filter(Boolean);
    this.recent = ids.flatMap((id) => this.index?.find((f) => f.id === id) ?? this.recent.find((f) => f.id === id) ?? []);
  }

  // ---- Reading --------------------------------------------------------------

  /** Shows the panel, with what it showed last. */
  show(): void {
    const { bench } = this;
    if (this.center) return;
    if (bench.studio.open || bench.data.open) this.beside = true;
    else bench.shell.show('learn');
  }

  /** Opens an entry, `node:` and a node type, or `code:` and a code. */
  async open(id: string, back = true): Promise<void> {
    const mine = ++this.#seen;
    if (this.center && back) this.#bench.way.leaving();
    this.show();
    try {
      const page = await this.#bench.backend.workbench({ op: 'learn_about', id });
      if (mine !== this.#seen) return;
      if (back && this.page && this.page.id !== page.id) this.#before = [...this.#before, this.page.id].slice(-30);
      this.page = page;
      this.problem = null;
      this.#remember(page);
      this.#mark(page.id);
    } catch (e) {
      if (mine === this.#seen) this.problem = toBackendError(e).message;
    }
  }
  /** The page before this one, or the list. */
  back(): void {
    const last = this.#before.at(-1);
    this.#before = this.#before.slice(0, -1);
    if (last !== undefined) void this.open(last, false);
    else this.list();
  }
  list(): void {
    if (this.center && this.page) this.#bench.way.leaving();
    this.#seen += 1;
    this.#before = [];
    this.page = null;
    this.problem = null;
  }
  #remember(page: LearningView): void {
    const title = page.entry?.title ?? page.node?.definition.display_name ?? page.id;
    const summary = page.entry?.summary ?? page.node?.definition.description ?? '';
    const one: Found = { id: page.id, kind: page.entry?.kind ?? 'node', title, summary };
    this.recent = [one, ...this.recent.filter((f) => f.id !== one.id)].slice(0, 6);
    this.#bench.shell.memory.set(RECENT, this.recent.map((f) => f.id).join('\n').slice(0, 480));
  }

  /** What is said about the node one has chosen, or the list. */
  here(): void {
    const { active } = this.#bench;
    const node = active.graph.nodes.find((n) => n.id === active.selectedNode);
    if (node?.data.known && node.data.bodies.length === 0) void this.open(`node:${node.data.typeId}`);
    else this.show();
  }

  // ---- The Learning Center -------------------------------------------------

  /** Opens the Learning Center, with the page the panel shows. */
  enter(): void {
    if (this.center) return;
    this.#bench.way.leaving();
    this.center = true;
    this.beside = false;
    void this.loadPaths();
  }
  /** Back to where one worked. */
  exit(): void {
    if (!this.center) return;
    this.#bench.way.leaving();
    this.center = false;
  }
  /** A part of the Learning Center, without a page. */
  go(section: SectionId): void {
    if (this.section === section && !this.page && !this.query) return;
    this.#bench.way.leaving();
    this.#seen += 1;
    this.page = null;
    this.problem = null;
    this.section = section;
    this.query = '';
    this.kind = null;
    void this.search();
    if (section === 'algorithms') void this.loadNodes();
  }
  stand(): LearnStand | null {
    return this.center ? { section: this.section, page: this.page?.id ?? null, query: this.query } : null;
  }
  /** Shows what `stand` said; `null`: the Learning Center is put away. */
  restore(stand: LearnStand | null): void {
    this.center = stand !== null;
    if (!stand) return;
    this.section = stand.section;
    this.query = stand.query;
    void this.search();
    if (stand.page) void this.open(stand.page, false);
    else this.list();
  }

  async loadNodes(): Promise<void> {
    if (this.nodes) return;
    const answer = await this.#bench.backend.workbench({ op: 'learn', kind: 'node' }).catch(() => null);
    this.nodes = answer?.found ?? [];
  }
  async loadPaths(): Promise<void> {
    if (this.paths.length > 0) return;
    const list = await this.#bench.backend.workbench({ op: 'learn', kind: 'path' }).catch(() => null);
    const all = await Promise.all((list?.found ?? []).map((f) => this.#bench.backend.workbench({ op: 'learn_about', id: f.id }).catch(() => null)));
    this.paths = all.filter((p): p is LearningView => p !== null);
    // Kept as the numbers of the steps, which stay short.
    const kept = (p: LearningView) => this.#bench.shell.memory.get(VIEWED + p.id, '').split(',').filter(Boolean).map(Number);
    const ids = (p: LearningView) => kept(p).flatMap((i) => p.entry?.path?.steps[i]?.entry ?? []);
    this.viewed = Object.fromEntries(this.paths.map((p) => [p.id, ids(p)]));
    if (this.page) this.#mark(this.page.id);
  }
  /** A step of a path that is looked at is marked as viewed there. */
  #mark(id: string): void {
    for (const path of this.paths) {
      const steps = path.entry?.path?.steps ?? [];
      const was = this.viewed[path.id] ?? [];
      if (!steps.some((s) => s.entry === id) || was.includes(id)) continue;
      const now = [...was, id];
      this.viewed = { ...this.viewed, [path.id]: now };
      const numbers = steps.flatMap((s, i) => (now.includes(s.entry) ? [i] : []));
      this.#bench.shell.memory.set(VIEWED + path.id, numbers.join(',').slice(0, 400));
    }
  }
  /** How far one is along a path: steps viewed, of all. */
  progress(path: LearningView): [number, number] {
    const steps = path.entry?.path?.steps ?? [];
    const seen = this.viewed[path.id] ?? [];
    return [steps.filter((s) => seen.includes(s.entry)).length, steps.length];
  }
  /** The path a page is a step of, with the steps before and after it. */
  along(id: string): { path: LearningView; at: number } | null {
    for (const path of this.paths) {
      const at = path.entry?.path?.steps.findIndex((s) => s.entry === id) ?? -1;
      if (at >= 0) return { path, at };
    }
    return null;
  }

  // ---- What is said where one works -----------------------------------------

  /** Notes on the inputs of a node type; asked for once, `null` until then. */
  node(type: string): NodeHelp | null {
    void this.#known;
    if (this.#nodes.has(type)) return this.#nodes.get(type) ?? null;
    this.#nodes.set(type, null);
    const answer = this.#bench.backend.workbench({ op: 'learn_about', id: `node:${type}` });
    answer.then((view) => this.#nodes.set(type, view.node ?? null), () => undefined).then(() => (this.#known += 1));
    return null;
  }
  /** What explains a code, if something does. */
  explains(code: string): Found | null {
    void this.#known;
    if (this.#codes.has(code)) return this.#codes.get(code) ?? null;
    this.#codes.set(code, null);
    const answer = this.#bench.backend.workbench({ op: 'learn_about', id: `code:${code}` });
    answer
      .then(({ id, entry }) => entry && this.#codes.set(code, { id, kind: entry.kind, title: entry.title, summary: entry.summary }), () => undefined)
      .then(() => (this.#known += 1));
    return null;
  }

  // ---- Doing ----------------------------------------------------------------

  /** Opens an example or tutorial in a folder of this program; `fresh` in a new one. */
  async begin(view: LearningView, fresh = false): Promise<void> {
    try {
      const copied: Copied = await this.#bench.backend.beginExample(view.id, fresh);
      const model = copied.open ? await this.#bench.open(copied.open) : null;
      if (!model) return;
      this.beside = false;
      this.center = false;
      this.#bench.shell.show('learn');
      if (view.entry?.tutorial) this.#to({ id: view.id, folder: copied.folder, at: 0, skipped: [] });
    } catch (e) {
      this.problem = toBackendError(e).message;
    }
  }
  /** Writes the files of an example where a person wants them. */
  async copy(view: LearningView): Promise<void> {
    const folder = await this.#bench.backend.pickFolder();
    if (!folder) return;
    try {
      const copied = await this.#bench.backend.workbench({ op: 'learn_copy', id: view.id, folder });
      this.#bench.active.notice = `${copied.written.length} files written to ${copied.folder}${copied.kept.length ? `; ${copied.kept.join(', ')} were there and stay as they are` : ''}`;
    } catch (e) {
      this.problem = toBackendError(e).message;
    }
  }

  /** The document the tutorial is done in, when it is the one shown. */
  readonly taught = $derived.by((): AppModel | null => {
    const path = this.bench.active.doc?.path;
    return this.lesson && path && samePath(folderOf(path), this.lesson.folder.replaceAll('\\', '/')) ? this.bench.active : null;
  });

  #to(lesson: Lesson | null): void {
    this.lesson = lesson;
    this.reached = [];
    this.#bench.shell.memory.set(AT, lesson ? [lesson.id, lesson.folder, lesson.at, lesson.skipped.join(',')].join('\n') : '');
  }
  skip(): void {
    const { lesson } = this;
    if (lesson) this.#to({ ...lesson, at: lesson.at + 1, skipped: [...lesson.skipped, lesson.at] });
  }
  backStep(): void {
    const { lesson } = this;
    if (!lesson || lesson.at === 0) return;
    this.#held = lesson.at - 1;
    this.#to({ ...lesson, at: lesson.at - 1, skipped: lesson.skipped.filter((s) => s < lesson.at - 1) });
  }
  /** Goes on from a step one went back to. */
  onward(): void {
    this.#held = null;
    const { lesson } = this;
    if (lesson) this.#to({ ...lesson, at: lesson.at + 1 });
  }
  leave(): void {
    this.#to(null);
  }
  /** Went back to this step to read it: it is not left by itself. */
  #held = $state<number | null>(null);
  readonly held = $derived(this.lesson !== null && this.#held === this.lesson.at);

  #looking = 0;
  async #look(): Promise<void> {
    const { lesson, taught } = this;
    if (!lesson || !taught) return;
    const mine = ++this.#looking;
    const looked = taught.imageSelection?.node ?? taught.selectedNode;
    const type = taught.scope === null ? (taught.graph.nodes.find((n) => n.id === looked)?.data.typeId ?? null) : null;
    const reached = await taught.backend.stepsReached(lesson.id, type).catch(() => null);
    if (mine !== this.#looking || !reached || this.lesson !== lesson) return;
    if (reached.some((r, i) => r !== this.reached[i])) this.reached = reached;
    if (reached[lesson.at] && !this.held) {
      this.#to({ ...lesson, at: lesson.at + 1 });
      this.reached = reached;
    }
  }

  dismissStart(): void {
    this.start = false;
    this.#bench.shell.memory.set(START, false);
  }
}
