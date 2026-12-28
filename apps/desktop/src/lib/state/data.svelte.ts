// The Dataset Studio's state: what the service says of the open dataset,
// what the person looks at and selected. Nothing here knows how a dataset
// works; every question and change is an operation of the service, changes
// one at a time and with the revision they were made for.

import { untrack } from 'svelte';
import type { Proposal } from '$lib/bindings/data/Proposal';
import type { QualityReport } from '$lib/bindings/data/QualityReport';
import type { ExploreReport } from '$lib/bindings/data/ExploreReport';
import type { DuplicateReport } from '$lib/bindings/data/DuplicateReport';
import type { CheckReport } from '$lib/bindings/data/CheckReport';
import type { AssociationReport } from '$lib/bindings/data/AssociationReport';
import type { Comparison } from '$lib/bindings/data/Comparison';
import type { LeakageReport } from '$lib/bindings/data/LeakageReport';
import type { Analysis } from '$lib/bindings/data/Analysis';
import type { AgreementReport } from '$lib/bindings/data/AgreementReport';
import type { Answers } from '$lib/bindings/data/Answers';
import type { Answers as OptimizeAnswers } from '$lib/bindings/optimization/Answers';
import type { Answers as TrainAnswers } from '$lib/bindings/training/Answers';
import type { Applied } from '$lib/bindings/data/Applied';
import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import type { Condition } from '$lib/bindings/data/Condition';
import type { DataContributionDescription } from '$lib/bindings/data/DataContributionDescription';
import type { DataEdit } from '$lib/bindings/data/DataEdit';
import type { DatasetEntry } from '$lib/bindings/data/DatasetEntry';
import type { GroupCount } from '$lib/bindings/data/GroupCount';
import type { Overview } from '$lib/bindings/data/Overview';
import type { Query } from '$lib/bindings/data/Query';
import type { ResourceLink } from '$lib/bindings/data/ResourceLink';
import type { Row } from '$lib/bindings/data/Row';
import type { SavedView } from '$lib/bindings/data/SavedView';
import type { Selection } from '$lib/bindings/data/Selection';
import type { Sort } from '$lib/bindings/data/Sort';
import { toBackendError, type BackendError } from '$lib/backend/api';
import type { Ask, DataApi, Loose, Op, TrainAsk, TrainOp, OptimizeAsk, OptimizeOp } from '$lib/backend/data';
import { AnnotateModel } from './annotate.svelte';
import { LabelModel } from './label.svelte';
import { StudioForms } from './studio-forms.svelte';
import { optionOf } from '$lib/data/options';
import { between, list, orNull, Shelf, soon, text } from '$lib/shell/kept';
import type { Journey } from '$lib/bindings/training/Journey';
import type { AppModel } from './app.svelte';
import { EvaluateModel, type EvaluatePlace } from './evaluate.svelte';
import { OptimizeModel } from './optimize.svelte';
import { TrainModel, type TrainPlace } from './train.svelte';
import { WorkflowChoice } from './workflow-choice.svelte';

interface Report<T> {
  found: T;
  of: number;
  /** What it was asked of, where that is more than the revision. */
  what?: string;
}
export interface Reports {
  check: Report<CheckReport>;
  quality: Report<QualityReport>;
  duplicates: Report<DuplicateReport>;
  associations: Report<AssociationReport>;
  agreement: Report<AgreementReport>;
  explore: Report<{ report: ExploreReport; like: string }>;
  analyze: Report<Analysis>;
  leakage: Report<LeakageReport>;
  compare: Report<Comparison>;
  proposal: Report<{ proposal: Proposal; stored: boolean; again: () => Promise<void> }>;
}
/** Where one is in the studio: enough to stand there again, and nothing of what was made. */
export interface DataPlace {
  path: string;
  version: string | null;
  tab: DataTab;
  conditions: Condition[];
  search: string;
  sort: Sort[];
  groupBy: string | null;
  inGroup: GroupCount | null;
  top: number;
  /** The option that is open. */
  option: string | null;
  label: string | null;
  annotate: string | null;
  evaluate: EvaluatePlace;
  train: TrainPlace;
}
/** The first five are the work, in its order; samples and the editor are looked into from everywhere. */
export type DataTab = 'setup' | 'label' | 'check' | 'train' | 'evaluate' | 'samples' | 'annotate';

const PAGE = 100;
/** Pages of rows kept; the rest is asked for again when scrolled to. */
const MAX_PAGES = 30;
const MAX_THUMBNAILS = 600;
const THUMBNAIL = 160;
const AT_ONCE = 4;
const POLL_MS = 200;
/** A change of the draft is looked at as a whole when no other follows. */
const SETTLED_MS = 800;
/** A list of samples longer than this is not worth remembering. */
const MOST_KEPT = 20_000;
const RECENT = 'openvision.datasets.recent';
const AUTHOR = 'openvision.datasets.author';

const condition = (v: unknown): v is Condition => typeof v === 'object' && v !== null && 'is' in v;
const sorted = (v: unknown): v is Sort => typeof v === 'object' && v !== null && 'by' in v;
/** Where one worked in a dataset, by its folder; what is wrong in it is refused by the service. */
interface Worked extends Pick<DataPlace, 'conditions' | 'search' | 'sort' | 'groupBy' | 'option' | 'annotate'> {
  table: boolean;
  size: number;
}
const places = new Shelf<Worked>(
  'openvision.datasets.places',
  2,
  {
    conditions: list(condition, 50),
    search: text(500),
    sort: list(sorted, 5),
    groupBy: orNull(text(200)),
    table: (v: unknown): v is boolean => typeof v === 'boolean',
    size: between(40, 1000),
    option: orNull(text(50)),
    annotate: orNull(text(50)),
  },
  { conditions: [], search: '', sort: [], groupBy: null, table: false, size: 140, option: null, annotate: null },
  30,
);

function stored(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
function store(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Remembered for this window only.
  }
}

/** What fulfils every condition. */
function all(of: Condition[]): Query {
  if (of.length === 0) return {};
  return { condition: of.length === 1 ? of[0]! : { is: 'all', of: [...of] } };
}

export class DataModel {
  readonly #at: () => AppModel;
  /** The document one works on. */
  get app(): AppModel {
    return this.#at();
  }
  readonly annotate: AnnotateModel;
  readonly label: LabelModel;
  /** What is filled in under Set up, Label and Check for this dataset. */
  forms = $state.raw() as StudioForms;
  readonly evaluate: EvaluateModel;
  readonly optimize: OptimizeModel;
  readonly train: TrainModel;
  /** The workflow that proposes annotations. */
  readonly proposing: WorkflowChoice;

  /** Whether the studio takes the window in place of the graph. */
  open = $state(false);
  tab = $state<DataTab>('samples');
  /** The option that is open in its place: what is missing elsewhere leads there. */
  option = $state<string | null>(null);
  /** The groups of options that are unfolded. */
  unfolded = $state.raw<readonly string[]>([]);
  /** Whether a version is being made. */
  freezing = $state(false);
  /** The class that is looked at under “Set up”; it stays while one looks at its samples. */
  classShown = $state<string | null>(null);
  /** How many samples have each class; null while it is not known. */
  used = $state.raw<Record<string, number> | null>(null);
  /** The option that was just led to: it comes into sight and has the focus. */
  reveal = $state<string | null>(null);
  /**
   * What was found out about this dataset, by what asked for it: it stays
   * while one looks at the samples behind it. `of` is the revision it is of.
   */
  reports = $state.raw<Partial<Reports>>({});
  /** Where one was before something shown led elsewhere: the way back. */
  before = $state.raw<DataPlace | null>(null);
  /** What is done of the work on this dataset, and what waits. */
  journey = $state.raw<Journey | null>(null);
  /** The version made last, to go on with it. */
  made = $state<string | null>(null);
  path = $state<string | null>(null);
  author = $state('');
  recent = $state.raw<string[]>([]);
  found = $state.raw<DatasetEntry[]>([]);
  /** The version shown; `null`: the draft, the only one that can be changed. */
  version = $state<string | null>(null);
  overview = $state.raw<Overview | null>(null);
  contributions = $state.raw<DataContributionDescription[]>([]);
  error = $state.raw<BackendError | null>(null);
  notice = $state<string | null>(null);
  busy = $state.raw<{ label: string; done: number; total: number; task: number } | null>(null);
  /** The task that was asked to stop; it may still have to end a step. */
  stopping = $state<number | null>(null);

  conditions = $state.raw<Condition[]>([]);
  /** Words looked for, beside the conditions. */
  search = $state('');
  /** How the samples are looked at, and how far down; kept while one works elsewhere. */
  readonly look = $state({ table: false, size: 140, top: 0 });
  sort = $state.raw<Sort[]>([]);
  groupBy = $state<string | null>(null);
  /** The group looked at. */
  inGroup = $state.raw<GroupCount | null>(null);
  total = $state(0);
  groups = $state.raw<GroupCount[]>([]);
  /** Rows by page; replaced as a whole when what is shown changes. */
  pages = $state.raw<ReadonlyMap<number, Row[]>>(new Map());

  selected = $state.raw<ReadonlySet<string>>(new Set());
  /** Every sample the query finds, whatever is on screen. */
  allSelected = $state(false);
  /** The last sample clicked: where a range selection begins. */
  anchor = $state<number | null>(null);

  readonly draft = $derived(this.version === null);
  /** Everything that must hold for a sample to be found. */
  readonly asked = $derived<Condition[]>(this.search.trim() === '' ? this.conditions : [...this.conditions, { is: 'text', contains: this.search.trim() }]);
  readonly query = $derived<Query>(all(this.asked));
  /** What is missing before anything can be labelled. */
  readonly wants = $derived.by<('pictures' | 'classes')[]>(() => {
    if (!this.overview) return [];
    return [...(this.overview.samples === 0 ? (['pictures'] as const) : []), ...(this.overview.header.schema.classes.some((c) => !c.retired) ? [] : (['classes'] as const))];
  });
  readonly classes = $derived<ReadonlyMap<string, ClassDefinition>>(new Map((this.overview?.header.schema.classes ?? []).map((c) => [c.id, c])));

  #turn: Promise<unknown> = Promise.resolve();
  #asked = 0;
  #task = 0;
  #loading = new Set<string>();
  #thumbnails = new Map<string, string>();
  /** Pictures asked for and not begun; the last asked for comes first. */
  #waiting: { go: (begin: boolean) => void; wanted: () => boolean }[] = [];
  #running = 0;

  constructor(at: () => AppModel) {
    this.#at = at;
    this.annotate = new AnnotateModel(this);
    this.label = new LabelModel(this);
    this.forms = new StudioForms(this);
    this.evaluate = new EvaluateModel(this);
    this.optimize = new OptimizeModel(this);
    this.train = new TrainModel(this);
    this.proposing = new WorkflowChoice(this);
  }

  get api(): DataApi {
    return this.app.backend.data;
  }

  className(id: string): string {
    return this.classes.get(id)?.name || id;
  }

  // Asking -----------------------------------------------------------------

  /** One question about the open dataset; errors are the caller's. */
  ask<O extends Op>(request: Ask<O>, version: string | null = this.version, task: number | null = null): Promise<Answers[O]> {
    if (this.path === null) return Promise.reject(new Error('no dataset is open'));
    return this.#waits(this.api.ask(this.path, version, request, this.author, task));
  }
  /** Questions that are not answered yet. */
  asking = $state(0);
  #waits<T>(answer: Promise<T>): Promise<T> {
    const turn = (by: number) => untrack(() => (this.asking += by));
    turn(1);
    return answer.finally(() => turn(-1));
  }

  /** The same of the training service. */
  askTraining<O extends TrainOp>(request: TrainAsk<O>, task: number | null = null): Promise<TrainAnswers[O]> {
    if (this.path === null) return Promise.reject(new Error('no dataset is open'));
    return this.#waits(this.api.train(this.path, request, this.author, task));
  }

  /** The same of the optimization service. */
  askOptimizer<O extends OptimizeOp>(request: OptimizeAsk<O>, task: number | null = null): Promise<OptimizeAnswers[O]> {
    if (this.path === null) return Promise.reject(new Error('no dataset is open'));
    return this.#waits(this.api.optimize(this.path, request, this.author, task));
  }

  /** Runs `action` and shows what went wrong. True when it worked. */
  async guard(action: () => Promise<void>): Promise<boolean> {
    this.error = null;
    try {
      await action();
      return true;
    } catch (e) {
      this.error = toBackendError(e);
      return false;
    }
  }

  /** A question whose answer is shown, or `null` and the error. */
  async answer<O extends Op>(request: Ask<O>, version: string | null = this.version): Promise<Answers[O] | null> {
    let found: Answers[O] | null = null;
    await this.guard(async () => {
      found = await this.ask(request, version);
    });
    return found;
  }

  /** A number to cancel an operation by. */
  newTask(): number {
    return ++this.#task;
  }

  /** A long operation: shows how far it is, and can be cancelled. */
  long<O extends Op>(label: string, request: Ask<O>, version: string | null = this.version): Promise<Answers[O] | null> {
    return this.work(label, (task) => this.ask(request, version, task));
  }
  async work<T>(label: string, what: (task: number) => Promise<T>): Promise<T | null> {
    if (this.busy) {
      this.notice = `“${this.busy.label}” is still going on. “${label}” was not begun: wait for it, or stop it.`;
      return null;
    }
    const task = this.newTask();
    this.busy = { label, done: 0, total: 0, task };
    const poll = setInterval(() => {
      void this.api.progress(task).then((p) => {
        if (p && this.busy?.task === task) this.busy = { label, done: p[0], total: p[1], task };
      });
    }, POLL_MS);
    let found: T | null = null;
    await this.guard(async () => {
      found = await what(task);
    });
    clearInterval(poll);
    this.busy = null;
    this.stopping = null;
    return found;
  }

  cancel(): void {
    if (!this.busy) return;
    this.stopping = this.busy.task;
    void this.api.cancel(this.busy.task);
  }

  // Opening ----------------------------------------------------------------

  async enter(): Promise<void> {
    this.open = true;
    if (this.author === '') this.author = stored(AUTHOR) ?? (await this.api.author().catch(() => ''));
    if (this.recent.length === 0) {
      try {
        const list: unknown = JSON.parse(stored(RECENT) ?? '[]');
        if (Array.isArray(list)) this.recent = list.filter((p): p is string => typeof p === 'string');
      } catch {
        this.recent = [];
      }
    }
  }
  leave(): void {
    this.open = false;
  }
  setAuthor(name: string): void {
    this.author = name.trim();
    store(AUTHOR, this.author);
  }

  async openAt(path: string): Promise<boolean> {
    return this.guard(async () => {
      const overview = await this.api.ask(path, null, { op: 'overview' }, this.author);
      this.#accept(overview);
      this.contributions = await this.ask({ op: 'contributions' });
      try {
        await this.reload();
      } catch (e) {
        if (this.asked.length === 0 && this.sort.length === 0 && this.groupBy === null) throw e;
        // What was filtered then means nothing in the dataset any more.
        [this.conditions, this.search, this.sort, this.groupBy] = [[], '', [], null];
        await this.reload();
      }
      void this.survey();
    });
  }

  #accept(overview: Overview): void {
    const other = this.path !== overview.path;
    if (other) this.#keep();
    this.path = overview.path;
    this.overview = overview;
    if (!other) return;
    // It begins where the work begins, filtered and sorted as it was.
    const was = places.get(overview.path);
    this.tab = this.wants.length > 0 ? 'setup' : 'label';
    this.notice = null;
    this.version = null;
    this.before = null;
    this.journey = null;
    this.made = null;
    this.classShown = null;
    this.used = null;
    this.freezing = false;
    this.reports = {};
    this.conditions = was?.conditions ?? [];
    this.search = was?.search ?? '';
    this.look.top = 0;
    this.look.table = was?.table ?? this.look.table;
    this.look.size = was?.size ?? this.look.size;
    this.option = was?.option ?? null;
    this.forms = new StudioForms(this);
    this.proposing.forget();
    this.label.reset();
    this.sort = was?.sort ?? [];
    this.groupBy = was?.groupBy ?? null;
    this.inGroup = null;
    this.clearSelection();
    this.#forgetThumbnails();
    this.annotate.reset();
    this.annotate.last = was?.annotate ?? null;
    this.evaluate.reset();
    this.optimize.reset();
    this.train.reset();
    this.recent = [overview.path, ...this.recent.filter((p) => p !== overview.path)].slice(0, 8);
    store(RECENT, JSON.stringify(this.recent));
  }

  async openDialog(): Promise<void> {
    const folder = await this.app.backend.pickFolder();
    if (folder === null) return;
    const found = await this.api.find(folder);
    if (found.length === 1) await this.openAt(found[0]!.path);
    else {
      this.found = found;
      if (found.length === 0) this.notice = 'The folder contains no dataset.';
    }
  }

  async create(name: string, license: string): Promise<void> {
    const folder = await this.app.backend.pickFolder();
    if (folder !== null) await this.createIn(folder, name, license);
  }
  createIn(folder: string, name: string, license = ''): Promise<boolean> {
    return this.guard(async () => {
      const overview = await this.api.ask(folder, null, { op: 'create', name, license }, this.author);
      await this.openAt(overview.path);
      this.tab = 'setup';
    });
  }

  close(): void {
    this.#keep();
    this.train.reset();
    if (this.path !== null) void this.api.close(this.path);
    this.path = null;
    this.overview = null;
    this.reports = {};
    this.before = null;
    this.journey = null;
    this.made = null;
    this.pages = new Map();
    this.total = 0;
    this.#forgetThumbnails();
    this.annotate.reset();
    this.evaluate.reset();
    this.optimize.reset();
  }

  /** Remembers where one works in this dataset, for the next time it is opened. */
  #keep(): void {
    if (this.path === null) return;
    // What a report led to was looked at in passing.
    const { conditions, search, sort, groupBy } = this.before ?? this;
    places.put(this.path, {
      ...{ conditions: JSON.stringify(conditions).length > MOST_KEPT ? [] : conditions, search, sort, groupBy },
      ...{ table: this.look.table, size: this.look.size, option: this.option, annotate: this.annotate.id ?? this.annotate.last },
    });
  }
  touched(): void {
    soon('dataset-place', () => this.#keep());
  }

  /** What is done and what waits, asked once for all changes that come together. */
  survey(): Promise<void> {
    const path = this.path;
    if (path === null) return Promise.resolve();
    return this.api.train(path, { op: 'journey' }, this.author, null).then(
      (journey) => void (this.path === path && (this.journey = journey)),
      // It is a help to find the way, and nothing depends on it.
      () => void (this.path === path && (this.journey = null)),
    );
  }

  /** Where one is in the studio. */
  place(): DataPlace | null {
    if (this.path === null) return null;
    return {
      path: this.path,
      version: this.version,
      tab: this.tab,
      conditions: this.conditions,
      search: this.search,
      sort: this.sort,
      groupBy: this.groupBy,
      inGroup: this.inGroup,
      top: this.look.top,
      option: this.option,
      label: this.label.id,
      annotate: this.annotate.id,
      evaluate: this.evaluate.place(),
      train: this.train.place(),
    };
  }
  /** Stands there again; only what is different is asked for. */
  async stand(place: DataPlace): Promise<void> {
    if (this.path !== place.path && !(await this.openAt(place.path))) return;
    const listed = (p: Pick<DataPlace, 'version' | 'conditions' | 'search' | 'sort' | 'groupBy' | 'inGroup'>) => JSON.stringify([p.version, p.conditions, p.search, p.sort, p.groupBy, p.inGroup]);
    const other = listed(this) !== listed(place);
    const version = place.version !== this.version;
    this.before = null;
    this.conditions = place.conditions;
    this.search = place.search;
    this.sort = place.sort;
    this.groupBy = place.groupBy;
    this.inGroup = place.inGroup;
    this.option = place.option;
    if (place.label !== null) this.label.at(place.label);
    if (other) this.clearSelection();
    if (version) await this.show(place.version);
    else if (other && !(await this.guard(() => this.reload()))) return;
    this.look.top = place.top;
    this.tab = place.tab;
    if (place.tab === 'annotate' && place.annotate !== null && place.annotate !== this.annotate.id) await this.annotate.open(place.annotate, this.placeOf(place.annotate));
    if (place.tab === 'evaluate') await this.evaluate.stand(place.evaluate);
    if (place.tab === 'train') await this.train.stand(place.train);
  }
  /** To another part, by the person's own choice: there is nothing to come back from. */
  go(tab: DataTab): void {
    if (tab === this.tab) return;
    this.app.bench.way.leaving();
    if (tab !== 'samples' && tab !== 'annotate' && tab !== 'label') this.before = null;
    this.tab = tab;
    void this.survey();
  }
  /** Opens an option in its place, on the part it belongs to. */
  shows(option: string): void {
    const tab = optionOf(option)?.tab;
    if (tab) this.go(tab);
    this.option = option;
    this.reveal = option;
  }
  /** Led elsewhere by what is shown here; `back` comes back. */
  #led(): DataPlace | null {
    this.app.bench.way.leaving();
    return this.before ?? this.place();
  }
  /** To a part by something shown here, such as what is missing for it. */
  async follow(tab: DataTab, then?: () => unknown): Promise<void> {
    const before = this.#led();
    this.tab = tab;
    await then?.();
    this.before = before;
  }

  async show(version: string | null): Promise<void> {
    this.version = version;
    this.clearSelection();
    await this.refresh();
  }

  // Samples ----------------------------------------------------------------

  /** How many samples have each class, whatever is filtered now; null when it cannot be said. */
  async classUse(): Promise<Record<string, number> | null> {
    try {
      const page = await this.ask({ op: 'page', query: {}, sort: [], group_by: 'class', offset: 0, limit: 1 });
      if (page.groups.length === 0 && page.total > 0) return null;
      return Object.fromEntries(page.groups.flatMap((g) => (g.value === null ? [] : [[g.value, g.samples]])));
    } catch {
      return null;
    }
  }

  /** Asks again for everything on screen. */
  async refresh(): Promise<void> {
    await this.guard(async () => {
      this.overview = await this.ask({ op: 'overview' });
      await this.reload();
      await this.annotate.refresh();
    });
  }

  /** The first page of what the filter finds now. */
  async reload(): Promise<void> {
    const turn = ++this.#asked;
    const page = await this.ask(this.#request(0));
    if (turn !== this.#asked) return;
    this.total = page.total;
    this.groups = page.groups;
    this.pages = new Map([[0, page.rows]]);
    this.#loading.clear();
    this.touched();
  }

  #request(page: number): Ask<'page'> {
    return {
      op: 'page',
      query: this.query as Loose<Query>,
      sort: this.sort,
      ...(this.groupBy ? { group_by: this.groupBy } : {}),
      ...(this.groupBy && this.inGroup ? { in_group: this.inGroup.value } : {}),
      offset: page * PAGE,
      limit: PAGE,
    };
  }

  /** Where a sample is among the rows that are here. */
  placeOf(id: string): number | null {
    for (const [page, rows] of this.pages) {
      const at = rows.findIndex((row) => row.id === id);
      if (at >= 0) return page * PAGE + at;
    }
    return null;
  }
  row(index: number): Row | undefined {
    return this.pages.get(Math.floor(index / PAGE))?.[index % PAGE];
  }

  /** Sees to it that the rows of a range are asked for. */
  need(from: number, to: number): void {
    const last = Math.min(to, this.total - 1);
    for (let page = Math.floor(from / PAGE); page <= Math.floor(last / PAGE); page++) {
      const turn = this.#asked;
      const key = `${turn}/${page}`;
      if (page < 0 || this.pages.has(page) || this.#loading.has(key)) continue;
      this.#loading.add(key);
      this.ask(this.#request(page))
        .then((answer) => {
          if (turn !== this.#asked) return;
          const next = new Map(this.pages);
          next.set(page, answer.rows);
          // The page furthest from the one asked for goes first.
          while (next.size > MAX_PAGES) {
            const far = [...next.keys()].reduce((a, b) => (Math.abs(a - page) >= Math.abs(b - page) ? a : b));
            next.delete(far);
          }
          this.pages = next;
        })
        .catch((e: unknown) => (this.error = toBackendError(e)))
        .finally(() => this.#loading.delete(key));
    }
  }

  async find(words: string): Promise<void> {
    if (words.trim() === this.search.trim()) return;
    this.search = words;
    this.inGroup = null;
    this.look.top = 0;
    this.clearSelection();
    await this.guard(() => this.reload());
  }
  report<K extends keyof Reports>(which: K, found: Reports[K]['found'] | null, what?: string): void {
    if (found !== null) this.reports = { ...this.reports, [which]: { found, of: this.overview?.revision ?? 0, ...(what === undefined ? {} : { what }) } };
  }
  /** Shows the samples something was said about. What was shown before is kept: `back`. */
  lead(samples: string[]): Promise<void> {
    return this.leadTo([{ is: 'listed', samples }]);
  }
  /** The same of every sample that fulfils something. */
  async leadTo(conditions: Condition[], tab: 'samples' | 'label' = 'samples'): Promise<void> {
    const before = this.#led();
    this.search = '';
    this.groupBy = null;
    this.tab = tab;
    await this.filter(conditions);
    this.before = before;
  }
  /**
   * Annotates one of several samples that were shown together: the arrows go
   * through them, and `back` leads to where they were shown.
   */
  async annotateAmong(sample: string | null, among: Condition[]): Promise<void> {
    const before = this.#led();
    // A frozen version is only looked at.
    if (!this.draft) await this.show(null);
    this.search = '';
    this.groupBy = null;
    await this.filter(among);
    this.before = before;
    const first = sample ?? this.row(0)?.id ?? null;
    if (first !== null) void this.annotate.open(first, this.placeOf(first));
    this.tab = 'annotate';
  }
  async back(): Promise<void> {
    const before = this.before;
    if (!before) return;
    this.app.bench.way.leaving();
    await this.stand(before);
    void this.survey();
  }
  async filter(conditions: Condition[]): Promise<void> {
    this.before = null;
    this.look.top = 0;
    this.conditions = conditions;
    this.inGroup = null;
    this.clearSelection();
    await this.guard(() => this.reload());
  }
  async order(sort: Sort[]): Promise<void> {
    this.look.top = 0;
    this.sort = sort;
    await this.guard(() => this.reload());
  }
  async group(by: string | null, group: GroupCount | null = null): Promise<void> {
    this.look.top = 0;
    this.groupBy = by;
    this.inGroup = group;
    this.clearSelection();
    await this.guard(() => this.reload());
  }
  async applyView(view: SavedView): Promise<void> {
    const c = view.query.condition;
    this.look.top = 0;
    this.search = '';
    this.conditions = c === undefined ? [] : c.is === 'all' ? c.of : [c];
    this.sort = view.sort ?? [];
    this.groupBy = view.group_by ?? null;
    this.inGroup = null;
    this.clearSelection();
    await this.guard(() => this.reload());
  }

  // Selection --------------------------------------------------------------

  clearSelection(): void {
    this.selected = new Set();
    this.allSelected = false;
    this.anchor = null;
  }
  selectAll(): void {
    this.selected = new Set();
    this.allSelected = true;
  }
  /** Asks for a calibration file and names it by its checksum. */
  async pickCalibration(): Promise<ResourceLink | null> {
    const path = await this.api.pickFile('Calibration', ['json']);
    return path === null ? null : await this.answer({ op: 'resource', path });
  }

  /** A click on a row: alone, added, or the range from the last one. */
  pick(index: number, how: 'one' | 'toggle' | 'range'): void {
    const row = this.row(index);
    if (!row) return;
    this.allSelected = false;
    const next = new Set(how === 'one' ? [] : this.selected);
    if (how === 'range' && this.anchor !== null) {
      const [from, to] = [Math.min(this.anchor, index), Math.max(this.anchor, index)];
      const away = new Set<number>();
      for (let i = from; i <= to; i++) {
        const at = this.row(i);
        if (at) next.add(at.id);
        else away.add(Math.floor(i / PAGE));
      }
      if (away.size > 0) void this.#pickAway([...away], from, to);
    } else {
      if (!next.delete(row.id)) next.add(row.id);
      this.anchor = index;
    }
    this.selected = next;
  }
  /** The part of a range whose rows are not here: asked for, and added if nothing else was selected since. */
  async #pickAway(pages: number[], from: number, to: number): Promise<void> {
    const [turn, anchor] = [this.#asked, this.anchor];
    await this.guard(async () => {
      const answers = await Promise.all(pages.map((page) => this.ask(this.#request(page)).then((a) => [page, a.rows] as const)));
      if (turn !== this.#asked || anchor !== this.anchor || this.allSelected) return;
      const next = new Set(this.selected);
      for (const [page, rows] of answers) rows.forEach((row, i) => page * PAGE + i >= from && page * PAGE + i <= to && next.add(row.id));
      this.selected = next;
    });
  }
  readonly selectedCount = $derived(this.allSelected ? this.total : this.selected.size);

  /** What a change of the selected samples is made to. */
  get selection(): Selection {
    if (!this.allSelected) return [...this.selected];
    const group = this.inGroup;
    const grouped: Condition[] = group && this.groupBy ? [{ is: 'grouped', by: this.groupBy, ...(group.value === null ? {} : { value: group.value }) }] : [];
    return { query: all([...this.asked, ...grouped]) };
  }

  // Changing ---------------------------------------------------------------

  /** Changes are sent one at a time, each with the revision it follows. */
  inOrder<T>(action: () => Promise<T>): Promise<T> {
    const next = this.#turn.then(action, action);
    this.#turn = next.catch(() => {});
    return next;
  }

  /** One change of the draft: all of it or nothing, one step to undo. */
  async edit(edit: Loose<DataEdit> | (() => Loose<DataEdit> | null), done?: (applied: Applied) => void): Promise<Applied | null> {
    let applied: Applied | null = null;
    await this.inOrder(() =>
      this.guard(async () => {
        // One that depends on what the last one made is written when its turn has come.
        if (typeof edit === 'function') {
          const now = edit();
          if (now === null) return;
          edit = now;
        }
        applied = await this.ask({ op: 'edit', edit, expected_revision: this.overview?.revision });
        // Before the next one is written.
        done?.(applied);
        await this.#changed(applied);
      }),
    );
    return applied;
  }

  /** A change another operation than `edit` makes, in its turn. */
  change(make: () => Promise<Applied | null>): Promise<unknown> {
    return this.inOrder(() =>
      this.guard(async () => {
        const applied = await make();
        if (applied) await this.#changed(applied);
      }),
    );
  }

  async #changed(applied: Applied): Promise<void> {
    this.overview = await this.ask({ op: 'overview' });
    soon('dataset-journey', () => void this.survey(), SETTLED_MS);
    // The rows on screen are asked for again where they are.
    const turn = ++this.#asked;
    const shown = [...this.pages.keys()];
    const pages = await Promise.all((shown.length ? shown : [0]).map((p) => this.ask(this.#request(p)).then((a) => [p, a] as const)));
    if (turn === this.#asked && pages[0]) {
      this.total = pages[0][1].total;
      this.groups = pages[0][1].groups;
      this.pages = new Map(pages.filter(([, a]) => a.rows.length > 0).map(([p, a]) => [p, a.rows]));
    }
    await this.annotate.refresh(applied);
  }

  undo(): Promise<boolean> {
    return this.#step('undo');
  }
  redo(): Promise<boolean> {
    return this.#step('redo');
  }
  #step(op: 'undo' | 'redo'): Promise<boolean> {
    return this.inOrder(() =>
      this.guard(async () => {
        const applied = await this.ask<'undo' | 'redo'>({ op }, null);
        await this.#changed(applied);
      }),
    );
  }

  async freeze(message: string, allowErrors: boolean, manage: boolean): Promise<string | null> {
    const record = await this.long('Freezing a version', { op: 'freeze', message, allow_errors: allowErrors, manage_images: manage }, null);
    if (!record) return null;
    this.notice = `Version ${record.id} holds ${record.samples} samples and is read-only.`;
    this.made = record.id;
    await this.refresh();
    void this.survey();
    return record.id;
  }

  // Thumbnails -------------------------------------------------------------

  /** A small picture that is there already: shown at once, without a wait. */
  knownThumbnail(sample: string, sha256: string): string | null {
    // Who knows only the sample (the queue of a selection) gives no checksum:
    // such pictures must not stand for each other.
    const key = sha256 || `sample:${sample}`;
    const known = this.#thumbnails.get(key);
    if (known === undefined) return null;
    this.#thumbnails.delete(key);
    this.#thumbnails.set(key, known);
    return known;
  }

  /** One picture large, for whoever looks at it; it is not kept here. */
  async picture(sample: string, side: number): Promise<string | null> {
    if (this.path === null) return null;
    const png = await this.api.thumbnail(this.path, this.version, sample, side).catch(() => null);
    return png === null ? null : URL.createObjectURL(new Blob([png], { type: 'image/png' }));
  }
  /**
   * An object URL of a sample's small picture; a few are made at a time.
   * What is looked at now comes before what was asked for earlier, and what
   * nobody looks at any more (`wanted`) is not made: then there is none.
   */
  async thumbnail(sample: string, sha256: string, wanted: () => boolean = () => true): Promise<string | null> {
    const key = sha256 || `sample:${sample}`;
    const known = this.knownThumbnail(sample, sha256);
    if (known !== null) return known;
    const [path, version] = [this.path, this.version];
    if (path === null) return null;
    if (this.#running >= AT_ONCE && !(await new Promise<boolean>((go) => this.#waiting.push({ go, wanted })))) return null;
    this.#running += 1;
    try {
      const png = await this.api.thumbnail(path, version, sample, THUMBNAIL);
      if (path !== this.path) return null;
      const made = this.#thumbnails.get(key);
      if (made !== undefined) return made;
      const url = URL.createObjectURL(new Blob([png], { type: 'image/png' }));
      this.#thumbnails.set(key, url);
      const first = this.#thumbnails.keys().next().value;
      if (this.#thumbnails.size > MAX_THUMBNAILS && first !== undefined) {
        URL.revokeObjectURL(this.#thumbnails.get(first)!);
        this.#thumbnails.delete(first);
      }
      return url;
    } catch {
      return null;
    } finally {
      this.#running -= 1;
      for (let next = this.#waiting.pop(); next; next = this.#waiting.pop()) {
        const begin = next.wanted();
        next.go(begin);
        if (begin) break;
      }
    }
  }
  #forgetThumbnails(): void {
    for (const url of this.#thumbnails.values()) URL.revokeObjectURL(url);
    this.#thumbnails.clear();
  }
}
