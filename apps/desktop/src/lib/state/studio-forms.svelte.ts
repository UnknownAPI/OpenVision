// What is filled in under Set up, Label and Check: kept here and not in the
// page, so that a folded option says what is set in it. Nothing is done before
// its button; what was asked is what is stored.

import type { Carrier } from '$lib/bindings/data/Carrier';
import type { Duplicates } from '$lib/bindings/data/Duplicates';
import type { Existing } from '$lib/bindings/data/Existing';
import type { Exported } from '$lib/bindings/data/Exported';
import type { FieldValue } from '$lib/bindings/data/FieldValue';
import type { GroupRule } from '$lib/bindings/data/GroupRule';
import type { ImportReport } from '$lib/bindings/data/ImportReport';
import type { ImportRequest } from '$lib/bindings/data/ImportRequest';
import type { PartitionRole } from '$lib/bindings/data/PartitionRole';
import type { Prepared } from '$lib/bindings/data/Prepared';
import type { Proposal } from '$lib/bindings/data/Proposal';
import type { PropagateRequest } from '$lib/bindings/data/PropagateRequest';
import type { ProposeRequest } from '$lib/bindings/data/ProposeRequest';
import type { Purpose } from '$lib/bindings/data/Purpose';
import type { Query } from '$lib/bindings/data/Query';
import type { ReviewState } from '$lib/bindings/data/ReviewState';
import type { Source } from '$lib/bindings/data/Source';
import type { SplitMethod } from '$lib/bindings/data/SplitMethod';
import type { SplitReport } from '$lib/bindings/data/SplitReport';
import type { SplitRequest } from '$lib/bindings/data/SplitRequest';
import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
import type { WorkflowUse } from '$lib/bindings/data/WorkflowUse';
import { toBackendError } from '$lib/backend/api';
import type { Loose } from '$lib/backend/data';
import type { DataModel } from './data.svelte';

/** Settings that know how they started. */
export class Settings<T extends object> {
  now = $state() as T;
  readonly start: T;
  constructor(start: T) {
    this.start = start;
    this.now = structuredClone(start);
  }
  differs(...keys: (keyof T)[]): boolean {
    return keys.some((k) => JSON.stringify(this.now[k]) !== JSON.stringify(this.start[k]));
  }
  reset(...keys: (keyof T)[]): void {
    for (const k of keys) this.now[k] = structuredClone(this.start[k]);
  }
}

/** Takes pictures and annotations in. Only what was shown may be imported. */
export class ImportForm {
  readonly #data: DataModel;
  readonly set = new Settings({
    format: '',
    parameters: {} as Record<string, FieldValue>,
    include: '',
    partition: '',
    duplicates: 'skip' as Duplicates,
    grouping: '' as '' | GroupRule['by'],
    separator: '_',
    parts: 1,
    groupField: '',
    tags: '',
    link: false,
    confirmed: false,
  });
  source = $state<string | null>(null);
  /** Where classes of the files go, once they are known. */
  classes = $state.raw<Record<string, string>>({});
  report = $state.raw<ImportReport | null>(null);
  #reported = $state('');
  readonly current = $derived(this.report !== null && !this.report.done && this.source !== null && this.#reported === JSON.stringify(this.request()));

  constructor(data: DataModel) {
    this.#data = data;
  }

  #group(): GroupRule | null {
    const { grouping, separator, parts, groupField } = this.set.now;
    if (grouping === 'folder') return { by: 'folder' };
    if (grouping === 'name') return { by: 'name', separator, parts };
    return grouping === 'field' && groupField ? { by: 'field', field: groupField } : null;
  }
  request(): Loose<ImportRequest> {
    const s = this.set.now;
    const lines = s.include.split('\n').map((l) => l.trim()).filter(Boolean);
    const list = s.tags.split(',').map((t) => t.trim()).filter(Boolean);
    const rule = this.#group();
    return {
      source: this.source!,
      duplicates: s.duplicates,
      link: s.link,
      parameters: $state.snapshot(s.parameters) as Record<string, FieldValue>,
      classes: this.classes,
      ...(s.format ? { format: s.format } : {}),
      ...(lines.length ? { include: lines } : {}),
      ...(s.partition ? { partition: s.partition } : {}),
      ...(list.length ? { tags: list } : {}),
      ...(rule ? { group: rule } : {}),
      ...(s.confirmed ? { state: 'accepted' } : {}),
    };
  }
  /** Chosen, it is looked at without another press; nothing is imported by that. */
  async pick(folder: boolean): Promise<void> {
    const data = this.#data;
    const path = folder ? await data.app.backend.pickFolder() : await data.api.pickFile('Annotations', ['json', 'csv', 'xml', 'yaml', 'txt', 'jsonl']);
    if (path === null) return;
    this.source = path;
    this.report = null;
    this.classes = {};
    await this.preview();
  }
  async preview(): Promise<void> {
    if (this.source === null) return;
    const asked = this.request();
    const report = await this.#data.long('Reading the files', { op: 'preview_import', ...asked });
    if (!report) return;
    this.report = report;
    this.#reported = JSON.stringify(asked);
  }
  async take(): Promise<void> {
    const made = await this.#data.long('Importing', { op: 'import', ...this.request() });
    if (!made) return;
    this.report = made.report;
    await this.#data.refresh();
    void this.#data.survey();
  }
  /** A class of the files becomes a new class, one of the dataset, or nothing (`''`). */
  give(from: string, to: string): void {
    const { [from]: _, ...rest } = this.classes;
    this.classes = to === 'new' ? rest : { ...rest, [from]: to === '-' ? '' : to };
  }
}

/** Which samples serve what, and whether anything is on both sides. */
export class SplitForm {
  readonly #data: DataModel;
  readonly set = new Settings({
    method: 'stratified' as SplitMethod['method'],
    by: 'class',
    time: 'added',
    seed: 1,
    shares: { train: 65, validation: 15, test: 20 } as Record<string, number>,
    together: [] as string[],
    reassign: false,
    near: true,
  });
  found = $state.raw<{ report: SplitReport; done: boolean; of: string } | null>(null);
  /** Why the division cannot be shown. */
  refused = $state<string | null>(null);
  readonly open = $derived.by(() => (this.#data.overview?.header.partitions ?? []).filter((p) => !p.locked));
  readonly whole = $derived(this.open.reduce((sum, p) => sum + (this.set.now.shares[p.id] ?? 0), 0));

  constructor(data: DataModel) {
    this.#data = data;
  }
  part(id: string): number {
    return this.whole > 0 ? (100 * (this.set.now.shares[id] ?? 0)) / this.whole : 0;
  }
  first(role: PartitionRole) {
    return this.open.find((p) => p.role === role);
  }
  /** Keeps this share, in percent, for the test; what is left is divided as it was. */
  keep(share: number): void {
    const test = this.first('test');
    if (!test) return;
    const others = this.open.filter((p) => p.id !== test.id && (this.set.now.shares[p.id] ?? 0) > 0);
    const rest = others.reduce((sum, p) => sum + this.set.now.shares[p.id]!, 0);
    const next: Record<string, number> = { [test.id]: share };
    for (const p of others) next[p.id] = Math.round(((100 - share) * this.set.now.shares[p.id]!) / rest);
    this.set.now.shares = next;
  }
  request(query: Query): Loose<SplitRequest> {
    const { method, seed, by, time, shares, together, reassign } = this.set.now;
    return {
      query: query as Loose<Query>,
      shares: this.open.filter((p) => (shares[p.id] ?? 0) > 0).map((p) => ({ partition: p.id, share: shares[p.id]! })),
      method: method === 'stratified' ? { method, seed, by: [by] } : method === 'temporal' ? { method, by: time } : { method: 'random', seed },
      together: [...together],
      reassign,
    };
  }
  /** Only what was shown may be done: a changed setting asks to look again. */
  current(query: Query): boolean {
    return this.found !== null && !this.found.done && this.found.of === this.#of(query);
  }
  #of(query: Query): string {
    return JSON.stringify([this.request(query), this.#data.overview?.revision]);
  }
  async preview(query: Query): Promise<void> {
    const of = this.#of(query);
    try {
      const made = await this.#data.ask({ op: 'preview_split', ...this.request(query) });
      this.refused = null;
      if (of === this.#of(query)) this.found = { report: made.report, done: false, of };
    } catch (e) {
      this.refused = toBackendError(e).message;
      this.found = null;
    }
  }
  async divide(query: Query): Promise<void> {
    const of = this.#of(query);
    const made = await this.#data.long('Dividing', { op: 'split', ...this.request(query) });
    if (!made) return;
    this.found = { report: made.report, done: true, of };
    await this.#data.refresh();
    void this.#data.survey();
  }
  async leakage(): Promise<void> {
    const { near, together } = this.set.now;
    this.#data.report('leakage', await this.#data.long('Looking for leakage', { op: 'leakage', ...(near ? { near: {} } : {}), apart: [...together], analyzers: {} }));
  }
}

/** Writes samples for other programs, and training data. */
export class ExportForm {
  readonly #data: DataModel;
  readonly set = new Settings({
    format: 'openvision.format.coco',
    parameters: {} as Record<string, FieldValue>,
    images: true,
    unconfirmed: false,
    purpose: 'evaluation' as Purpose,
    task: 'classification' as TrainingTask,
    train: 'train',
    validation: 'validation',
  });
  exported = $state.raw<Exported | null>(null);
  prepared = $state.raw<Prepared | null>(null);

  constructor(data: DataModel) {
    this.#data = data;
  }
  #name(): string {
    return this.#data.overview!.header.name || 'dataset';
  }
  async write(): Promise<void> {
    const data = this.#data;
    const { format, images, unconfirmed, purpose } = this.set.now;
    const target = await data.api.pickTarget(`${this.#name()}-${data.version ?? 'draft'}`);
    if (target === null) return;
    const parameters = $state.snapshot(this.set.now.parameters) as Record<string, FieldValue>;
    this.exported = await data.long('Writing', { op: 'export', format, target, query: data.query as Loose<Query>, parameters, images, unconfirmed, purpose, ...(data.version ? { version: data.version } : {}) });
  }
  async prepare(): Promise<void> {
    const data = this.#data;
    const { task, train, validation } = this.set.now;
    const of = (partition: string) => ({ condition: { is: 'partition' as const, partition } });
    const target = await data.api.pickTarget(`${this.#name()}-${task}`);
    if (target === null || data.version === null) return;
    this.prepared = await data.long('Preparing', {
      op: 'prepare_training',
      task,
      version: data.version,
      target,
      training: of(train),
      ...(validation ? { validation: of(validation) } : {}),
      test: data.overview!.header.partitions.filter((p) => p.role === 'test').map((p) => p.id),
    });
  }
}

/** What suggests, for which samples, and what becomes of many at once. */
export class SuggestForm {
  readonly #data: DataModel;
  readonly set = new Settings({
    existing: 'replace_same' as Existing,
    from: '',
    by: 'matrix' as 'matrix' | 'workflow',
    dx: 0,
    dy: 0,
    output: '',
    inverse: false,
    cls: '',
    source: '',
    least: null as number | null,
    most: null as number | null,
  });

  constructor(data: DataModel) {
    this.#data = data;
  }

  /** Several samples selected are meant; one is only the one looked at. */
  readonly chosen = $derived.by(() => this.#data.selectedCount > 1);
  /** What the filter finds, or what is selected of it. */
  readonly where = $derived.by((): Query => {
    const data = this.#data;
    return !this.chosen || data.allSelected ? data.query : { condition: { is: 'listed', samples: [...data.selected] } };
  });
  readonly count = $derived.by(() => (this.chosen ? this.#data.selectedCount : this.#data.total));
  readonly scope = $derived.by(() => {
    const data = this.#data;
    const which = `${this.count} ${this.chosen ? 'selected ' : ''}sample${this.count === 1 ? '' : 's'}`;
    return `${which}${this.chosen ? '' : data.asked.length > 0 ? ' matching the filter' : ', the entire dataset'}`;
  });
  readonly held = $derived.by(() => !this.#data.draft || this.#data.busy !== null);
  /** The one thing that is missing before a workflow can suggest. */
  readonly missing = $derived.by(() => {
    const choice = this.#data.proposing;
    if (!this.#data.draft) return 'A frozen version cannot be changed';
    if (!choice.use) return 'Choose a workflow first';
    if (choice.rules.length === 0) return 'Map at least one output to a target';
    return choice.ready ? '' : 'Assign all required inputs';
  });

  /** Looks first; `again` stores what was shown, also when the form or the filter changed since. */
  async #look(ask: (apply: boolean, task: number) => Promise<{ proposal: Proposal }>): Promise<void> {
    const data = this.#data;
    const go = async (apply: boolean): Promise<void> => {
      const made = await data.work(apply ? 'Storing suggestions' : 'Looking for suggestions', (task) => ask(apply, task));
      if (made) data.report('proposal', { proposal: made.proposal, stored: apply, again: () => go(true) });
      if (made && apply) {
        await data.refresh();
        void data.survey();
      }
    };
    await go(false);
  }
  propose(): Promise<void> {
    const choice = this.#data.proposing;
    if (!choice.use) return Promise.resolve();
    const request: Loose<ProposeRequest> = { query: this.where as Loose<Query>, rules: choice.rules as Loose<ProposeRequest['rules']>, existing: this.set.now.existing };
    const workflow = choice.use as Loose<WorkflowUse>;
    return this.#look((apply, task) => this.#data.ask({ op: 'propose', workflow, request, apply }, undefined, task));
  }
  /** The label of the labelled samples that look most alike, for those without one. */
  alike(): Promise<void> {
    const query = this.where as Loose<Query>;
    return this.#look((apply, task) => this.#data.ask({ op: 'propose_alike', request: { query }, apply }, undefined, task));
  }
  propagate(): Promise<void> {
    const { from, by, dx, dy, output, inverse } = this.set.now;
    const choice = this.#data.proposing;
    const carrier: Loose<Carrier> = by === 'matrix' ? { by, matrix: [1, 0, dx, 0, 1, dy, 0, 0, 1] } : { by, output, inverse };
    const request: Loose<PropagateRequest> = { from: from.trim(), annotations: [], to: this.where as Loose<Query>, carrier };
    const workflow = by === 'workflow' && choice.use ? { workflow: choice.use as Loose<WorkflowUse> } : {};
    return this.#look((apply, task) => this.#data.ask({ op: 'propagate', request, apply, ...workflow }, undefined, task));
  }
  async review(state: ReviewState): Promise<void> {
    const data = this.#data;
    const { cls, source, least, most } = this.set.now;
    const done = await data.edit({
      edit: 'review_proposals',
      samples: this.chosen ? data.selection : { query: data.query },
      state,
      ...(cls ? { class: cls } : {}),
      ...(source ? { source: source as Source } : {}),
      ...(least === null ? {} : { minimum_score: least }),
      ...(most === null ? {} : { maximum_score: most }),
    });
    if (done) data.notice = `${done.summary}: ${done.annotations.length} annotations.`;
  }
}

export const CHECKS = ['check', 'associations', 'leakage', 'quality', 'duplicates', 'explore'] as const;
export type CheckPart = (typeof CHECKS)[number] | 'agreement' | 'analyze';
/** What takes longer than this is not done again by itself after a change. */
const QUICK_MS = 2000;

/** What Check looks at. What needs nothing is looked for without being asked. */
export class CheckForm {
  readonly #data: DataModel;
  readonly set = new Settings({
    scope: 'all' as 'all' | 'filter',
    by: '',
    near: true,
    target: 'label',
    first: '',
    second: '',
    vectors: 'picture' as 'picture' | 'image_values',
    similar: '',
    analyzer: '',
    parameters: {} as Record<string, FieldValue>,
  });
  /** Why a check could not be made, by the check. */
  lacks = $state.raw<Partial<Record<CheckPart, string>>>({});
  readonly #took = new Map<CheckPart, number>();
  /** Of what a check could not be made: it is not tried again by itself until that changed. */
  readonly #failed = new Map<CheckPart, string>();

  constructor(data: DataModel) {
    this.#data = data;
  }

  /** The whole dataset, whatever Label or Samples show, unless a person wants what the filter finds. */
  readonly filtered = $derived.by(() => this.set.now.scope === 'filter' && this.#data.asked.length > 0);
  readonly query = $derived.by((): Query => (this.filtered ? this.#data.query : {}));
  readonly count = $derived.by(() => (this.filtered ? this.#data.total : (this.#data.overview?.samples ?? 0)));
  /** What a check is of: the samples, and what they are now. */
  readonly of = $derived.by(() => `${this.#data.version ?? ''}/${this.#data.overview?.revision}/${JSON.stringify(this.query)}`);
  /** `done`: of what is there now; `old`: the data or the filter changed since. */
  state(part: CheckPart): 'none' | 'old' | 'done' {
    const report = this.#data.reports[part];
    return !report ? 'none' : report.of === this.#data.overview?.revision && (report.what ?? this.of) === this.of ? 'done' : 'old';
  }

  async #ask(part: CheckPart, task: number): Promise<void> {
    const data = this.#data;
    const s = this.set.now;
    const query = this.query as Loose<Query>;
    const ask = data.ask.bind(data);
    // What it is of is what was asked, whatever changes meanwhile.
    const of = this.of;
    if (part === 'check') data.report(part, await ask({ op: 'check', query }, undefined, task), of);
    else if (part === 'quality') data.report(part, await ask({ op: 'quality', query, variables: [], ...(s.by ? { by: s.by } : {}) }, undefined, task), of);
    else if (part === 'duplicates') data.report(part, await ask({ op: 'duplicates', query, ...(s.near ? { near: {} } : {}) }, undefined, task), of);
    else if (part === 'associations') data.report(part, await ask({ op: 'associations', query, target: s.target }, undefined, task), of);
    else if (part === 'agreement') data.report(part, await ask({ op: 'agreement', query, first: { author: s.first.trim() }, second: { author: s.second.trim() } }, undefined, task), of);
    else if (part === 'leakage') data.report(part, await ask({ op: 'leakage', ...(data.forms.split.set.now.near ? { near: {} } : {}), apart: [...data.forms.split.set.now.together], analyzers: {} }, undefined, task));
    else if (part === 'explore') {
      const like = s.similar.trim();
      data.report(part, { report: await ask({ op: 'explore', request: { query, vectors: { kind: s.vectors }, distance: 'euclidean', ...(like ? { similar_to: like } : {}), diverse: 10 } }, undefined, task), like }, of);
    } else if (s.analyzer) data.report(part, await ask({ op: 'analyze', analyzer: s.analyzer, parameters: $state.snapshot(s.parameters) as Record<string, FieldValue>, query }, undefined, task), of);
  }

  readonly ready = (part: CheckPart): boolean => (part === 'agreement' ? this.set.now.first.trim() !== '' && this.set.now.second.trim() !== '' : part !== 'analyze' || this.set.now.analyzer !== '');

  /** One check a person asked for: what goes wrong is said as an error. */
  async run(part: CheckPart): Promise<void> {
    const done = await this.#data.work('Checking the dataset', async (task) => {
      await this.#ask(part, task);
      return true;
    });
    if (done && this.lacks[part]) this.lacks = { ...this.lacks, [part]: undefined };
  }

  /**
   * Everything that needs nothing from a person, one after the other and as
   * one task. `all`: also what is known to take long and was looked at before.
   */
  async look(all: boolean): Promise<void> {
    const data = this.#data;
    if (data.busy || data.path === null || this.count === 0) return;
    const parts = CHECKS.filter((p) => all || (this.state(p) === 'none' && this.#failed.get(p) !== this.of) || (this.state(p) === 'old' && this.#failed.get(p) !== this.of && (this.#took.get(p) ?? 0) < QUICK_MS));
    const left = parts.filter((p) => this.state(p) !== 'done');
    if (left.length === 0) return;
    const [path, of] = [data.path, this.of];
    await data.work('Looking through the dataset', async (task) => {
      for (const part of left) {
        if (data.stopping === task) return left.forEach((p) => this.state(p) !== 'done' && this.#failed.set(p, of));
        if (data.path !== path || this.of !== of) return;
        const begun = performance.now();
        try {
          await this.#ask(part, task);
          this.lacks = { ...this.lacks, [part]: undefined };
          this.#failed.delete(part);
        } catch (e) {
          const { kind, message } = toBackendError(e);
          this.#failed.set(part, of);
          // Stopped by a person: nothing of it begins again by itself.
          if (kind === 'cancelled') return left.forEach((p) => this.state(p) !== 'done' && this.#failed.set(p, of));
          this.lacks = { ...this.lacks, [part]: message };
        }
        this.#took.set(part, performance.now() - begun);
      }
    });
  }
}

/** The forms of one dataset; another one begins with its own. */
export class StudioForms {
  readonly import: ImportForm;
  readonly split: SplitForm;
  readonly export: ExportForm;
  readonly suggest: SuggestForm;
  readonly check: CheckForm;
  constructor(data: DataModel) {
    this.import = new ImportForm(data);
    this.split = new SplitForm(data);
    this.export = new ExportForm(data);
    this.suggest = new SuggestForm(data);
    this.check = new CheckForm(data);
  }
}
