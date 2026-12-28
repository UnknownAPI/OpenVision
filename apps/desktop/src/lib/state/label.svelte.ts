// Labelling: which picture it is about, how many wait, what can suggest
// labels, and what becomes of what was suggested. A suggestion is no label
// before a person took it; the service sees to that, this only asks for it.

import type { ClassDefinition } from '$lib/bindings/data/ClassDefinition';
import type { Condition } from '$lib/bindings/data/Condition';
import type { DataEdit } from '$lib/bindings/data/DataEdit';
import type { InterfaceOutput } from '$lib/bindings/data/InterfaceOutput';
import type { Query } from '$lib/bindings/data/Query';
import type { ReviewState } from '$lib/bindings/data/ReviewState';
import type { Row } from '$lib/bindings/data/Row';
import type { Target } from '$lib/bindings/data/Target';
import type { WorkflowInterface } from '$lib/bindings/data/WorkflowInterface';
import type { Trained } from '$lib/bindings/training/Trained';
import type { Loose } from '$lib/backend/data';
import type { DataModel } from './data.svelte';

/** As many classes have a number key and are counted. */
export const KEYS = 9;
export type Show = 'all' | 'bare' | 'suggested' | 'again' | `class:${string}`;
/** A workflow that could suggest: what it is, and what its outputs would become. */
export interface Suggests {
  path: string;
  face: WorkflowInterface;
  becomes: Record<string, Target>;
}

const all = (of: Condition[]): Query => (of.length === 0 ? {} : { condition: of.length === 1 ? of[0]! : { is: 'all', of } });
const any = (of: Condition[]): Condition => (of.length === 1 ? of[0]! : { is: 'any', of });

export class LabelModel {
  readonly #data: DataModel;
  /** The picture that is shown large and that the keys are for. */
  id = $state<string | null>(null);
  /** It, when it is on none of the pages that are here. */
  #away = $state.raw<Row | null>(null);
  top = $state(0);
  /** Whether the sources are offered. */
  asking = $state(false);
  /** How many samples each way to look at them finds. */
  counts = $state.raw<Partial<Record<Show, number>>>({});
  /** Pictures on which a suggested label waits, of those shown. */
  waiting = $state(0);
  /** The same of suggested shapes, which are looked at in the editor. */
  shapes = $state(0);
  open = $state.raw<Suggests | null>(null);
  /** Why the open workflow cannot suggest. */
  why = $state('');
  models = $state.raw<Trained[]>([]);
  #turn = 0;

  constructor(data: DataModel) {
    this.#data = data;
  }

  reset(): void {
    this.id = null;
    this.#away = null;
    this.top = 0;
    this.asking = false;
    this.counts = {};
    this.waiting = 0;
    this.shapes = 0;
    this.open = null;
    this.models = [];
  }

  readonly classes = $derived.by<ClassDefinition[]>(() => (this.#data.overview?.header.schema.classes ?? []).filter((c) => !c.retired));
  readonly labels = $derived(this.classes.filter((c) => c.role === 'label'));
  readonly placed = $derived(this.classes.filter((c) => c.role !== 'label'));
  readonly single = $derived.by(() => this.#data.overview?.header.schema.single_label ?? false);
  readonly index = $derived.by(() => (this.id === null ? null : this.#data.placeOf(this.id)));
  readonly row = $derived.by<Row | null>(() => {
    if (this.index !== null) return this.#data.row(this.index) ?? null;
    return this.#away?.id === this.id ? this.#away : null;
  });

  /** The labels a person confirmed. */
  given(row: Row): string[] {
    return this.labels.filter((c) => row.annotations?.some((a) => a.class === c.id && a.truth)).map((c) => c.id);
  }
  /** What is suggested for it and is no label yet, the surest first. */
  suggested(row: Row) {
    const labels = new Set(this.labels.map((c) => c.id));
    return (row.annotations ?? []).filter((a) => a.state === 'proposed' && labels.has(a.class)).sort((a, b) => (b.score ?? 0) - (a.score ?? 0));
  }
  shapesOf(row: Row): number {
    return (row.annotations ?? []).filter((a) => a.state === 'proposed' && a.placed).length;
  }

  // Which are shown ----------------------------------------------------------

  /** Whatever has no label a person confirmed; where nothing is a label, what nothing is said of. */
  readonly bare = $derived<Condition>(
    this.labels.length === 0 ? { is: 'status', status: 'unannotated' } : { is: 'not', of: any(this.labels.map((c) => ({ is: 'annotations', filter: { class: c.id, truth: true } }))) },
  );
  condition(show: Show): Condition | null {
    if (show === 'all') return null;
    if (show === 'bare') return this.bare;
    if (show === 'suggested') return { is: 'annotations', filter: { state: 'proposed' } };
    if (show === 'again') return { is: 'status', status: 'needs_correction' };
    return { is: 'annotations', filter: { class: show.slice(6), truth: true } };
  }
  readonly shows = $derived<Show[]>(['all', 'bare', ...this.labels.slice(0, KEYS).map((c): Show => `class:${c.id}`), 'suggested', 'again']);
  /** Which of them is what the filter is now; null when it is something else. */
  readonly show = $derived.by<Show | null>(() => {
    const data = this.#data;
    if (data.search.trim() !== '' || data.inGroup !== null) return null;
    const now = JSON.stringify(data.conditions);
    return this.shows.find((s) => JSON.stringify([this.condition(s)].filter((c) => c !== null)) === now) ?? null;
  });
  async look(show: Show): Promise<void> {
    const data = this.#data;
    const condition = this.condition(show);
    data.search = '';
    this.top = 0;
    await data.filter(condition === null ? [] : [condition]);
    this.settle();
  }

  async #total(conditions: Condition[]): Promise<number> {
    return (await this.#data.ask({ op: 'page', query: all(conditions) as Loose<Query>, sort: [], offset: 0, limit: 1 })).total;
  }
  /** Which suggested labels “accept the rest” takes: where only one label can hold, none beside one a person gave. */
  readonly #rest = $derived.by<Condition[]>(() => {
    const proposed: Condition[] = this.labels.map((c) => ({ is: 'annotations', filter: { class: c.id, state: 'proposed' } }));
    return [...this.#data.asked, any(proposed), ...(this.single ? [this.bare] : [])];
  });
  /**
   * Counts again: a help to see how far one is, and nothing depends on it.
   * Where the pictures are not shown, only what waits is counted.
   */
  async count(all = true): Promise<void> {
    const turn = ++this.#turn;
    const data = this.#data;
    const shows: Show[] = all ? this.shows : ['bare'];
    if (data.path === null) return;
    const totals = await Promise.all([
      ...shows.map((s) => this.#total([this.condition(s)].filter((c) => c !== null))),
      all && this.labels.length > 0 ? this.#total(this.#rest) : 0,
      all && this.placed.length > 0 ? this.#total([...data.asked, { is: 'annotations', filter: { state: 'proposed', placed: true } }]) : 0,
    ]).catch(() => null);
    if (turn !== this.#turn || totals === null) return;
    this.counts = { ...(all ? {} : this.counts), ...Object.fromEntries(shows.map((s, i) => [s, totals[i]!])) };
    if (all) [this.waiting, this.shapes] = [totals[shows.length]!, totals[shows.length + 1]!];
  }

  // Which one ----------------------------------------------------------------

  at(id: string, row: Row | null = null): void {
    this.id = id;
    this.#away = row;
  }
  /** There is always one while there is any. */
  settle(): void {
    if (this.row === null) this.at(this.#data.row(0)?.id ?? '');
    if (this.id === '') this.id = null;
  }
  step(by: number): void {
    const last = this.#data.total - 1;
    const row = this.#data.row(Math.min(last, Math.max(0, (this.index ?? -1) + by)));
    if (row) this.at(row.id);
  }
  /** The next without a label after this one, else the first before it. */
  #next(): Row | null {
    const data = this.#data;
    const from = this.index ?? -1;
    const free = (i: number) => {
      const row = data.row(i);
      return row && row.id !== this.id && this.given(row).length === 0 ? row : null;
    };
    for (let i = from + 1; i < data.total && data.row(i); i++) if (free(i)) return free(i);
    for (let i = 0; i < from && data.row(i); i++) if (free(i)) return free(i);
    return null;
  }

  // Saying what it is --------------------------------------------------------

  /** What a key or a press is for: what is selected, or the picture that is shown. */
  readonly meant = $derived.by(() => (this.#data.selectedCount > 1 ? this.#data.selection : this.id === null ? null : [this.id]));
  readonly held = $derived.by(() => !this.#data.draft || this.row === null || this.#locked(this.row));
  #locked(row: Row): boolean {
    return this.#data.overview?.header.partitions.some((p) => p.id === row.partition && p.locked) ?? false;
  }

  /** One change; the next picture without a label comes by itself when this one had none. */
  async #say(edits: Loose<DataEdit>[], summary: string, on: boolean): Promise<void> {
    const data = this.#data;
    const row = this.row;
    if (edits.length === 0 || (data.selectedCount <= 1 && this.held)) return;
    const several = data.selectedCount > 1;
    const next = on && !several && row !== null && this.given(row).length === 0 ? this.#next() : null;
    const edit = edits.length === 1 ? edits[0]! : ({ edit: 'batch', summary, edits } as Loose<DataEdit>);
    if (next) this.at(next.id, next);
    const done = await data.edit(edit);
    if (!done && row && next) this.at(row.id, row);
    if (!this.row) this.settle();
  }
  /** Gives a label; the one it has already is taken off. */
  label(id: string): Promise<void> {
    if (this.meant === null) return Promise.resolve();
    const has = this.#data.selectedCount <= 1 && this.row !== null && this.given(this.row).includes(id);
    return this.#say([{ edit: 'label', samples: this.meant, class: id, present: !has }], '', !has);
  }
  clear(): Promise<void> {
    const several = this.#data.selectedCount > 1;
    const given = several ? this.labels.map((c) => c.id) : this.row ? this.given(this.row) : [];
    return this.#say(given.map((id) => ({ edit: 'label', samples: this.meant!, class: id, present: false })), 'take the labels off', false);
  }
  /** Takes what is suggested for this one: of several, where only one can hold, the surest. */
  accept(row: Row | null = this.row): Promise<void> {
    if (!row) return Promise.resolve();
    if (row.id !== this.id) this.at(row.id, row);
    const classes = [...new Set(this.suggested(row).map((a) => a.class))].slice(0, this.single ? 1 : undefined);
    return this.#say(classes.map((id) => ({ edit: 'label', samples: [row.id], class: id, present: true })), `accept ${classes.length} suggested labels`, true);
  }
  strike(row: Row | null = this.row): Promise<void> {
    if (!row) return Promise.resolve();
    if (row.id !== this.id) this.at(row.id, row);
    const classes = [...new Set(this.suggested(row).map((a) => a.class))];
    return this.#say(classes.map((id) => this.#review([row.id], id, 'rejected')), `reject ${classes.length} suggested labels`, false);
  }
  #review(samples: string[] | { query: Query }, id: string, state: ReviewState): Loose<DataEdit> {
    return { edit: 'review_proposals', samples: samples as Loose<string[]>, class: id, state };
  }
  /** Every suggested label of the pictures shown that was not struck: one step, and one to undo. */
  async rest(): Promise<void> {
    if (!this.#data.draft || this.waiting === 0) return;
    const query = all(this.#rest);
    // What becomes a label here is no sample without one any more, so all are meant as they are now.
    const found = await this.#data.answer({ op: 'page', query: query as Loose<Query>, sort: [], offset: 0, limit: 1 });
    if (!found || found.total === 0) return;
    const edits = this.labels.map((c) => this.#review({ query }, c.id, 'accepted'));
    const done = await this.#data.edit(edits.length === 1 ? edits[0]! : { edit: 'batch', summary: `accept ${found.total} suggested labels`, edits });
    if (done) this.#data.notice = `${done.samples.length} suggested ${done.samples.length === 1 ? 'label is a label' : 'labels are labels'} now. Undo takes all of them back.`;
  }
  /** Marks it to be looked at again, or takes the mark off. */
  async again(): Promise<void> {
    if (this.meant === null || !this.row || (this.#data.selectedCount <= 1 && this.held)) return;
    await this.#data.edit({ edit: 'set_state', samples: this.meant, state: this.row.state === 'needs_correction' ? null : 'needs_correction' });
  }

  // What can suggest ---------------------------------------------------------

  /** Whether an output can say the name of a class: a text, or one of several choices. */
  #names(o: InterfaceOutput): boolean {
    return typeof o.type === 'string' && (o.type === 'core.string' || this.#data.app.types.get(o.type)?.kind === 'enum');
  }
  /** What the outputs of a workflow would become if nobody says anything else. */
  guess(face: WorkflowInterface): Record<string, Target> {
    const becomes: Record<string, Target> = {};
    const name = this.labels.length > 0 ? face.outputs.find((o) => !o.placed && this.#names(o)) : undefined;
    if (name) becomes[name.id] = { as: 'annotations' };
    // Which of several classes a shape is cannot be guessed.
    const shape = face.outputs.find((o) => o.placed);
    if (shape && this.placed.length === 1) becomes[shape.id] = { as: 'annotations', class: this.placed[0]!.id };
    return becomes;
  }
  async #suggests(path: string): Promise<Suggests> {
    const face = await this.#data.ask({ op: 'workflow', path });
    return { path, face, becomes: this.guess(face) };
  }
  /** Looks what each source has to offer. */
  async offer(): Promise<void> {
    this.asking = true;
    const data = this.#data;
    const doc = data.app.doc;
    this.open = null;
    this.why = !doc ? 'No workflow is open.' : doc.path === null ? 'It has no file yet. Save it first: suggestions run the saved file.' : '';
    void data.askTraining({ op: 'models' }).then(
      (models) => (this.models = models.filter((m) => m.workflow !== null && m.stage !== 'retired')),
      () => (this.models = []),
    );
    if (!doc?.path) return;
    try {
      this.open = await this.#suggests(doc.path);
      this.why = this.open.face.problems[0] ?? '';
    } catch (e) {
      this.why = e instanceof Error ? e.message : ((e as { message?: string }).message ?? 'It cannot be read.');
    }
  }
  /** What a workflow would become labels or shapes of, in a few words. */
  tells(s: Suggests): string {
    const of = Object.entries(s.becomes).map(([output, t]) => ('class' in t && t.class ? `${this.#data.className(t.class)} from “${output}”` : `the class “${output}” names`));
    return of.join(', ');
  }
  /** Chosen, it is looked at at once when nothing is missing; else what is missing is shown. */
  async from(s: Suggests): Promise<void> {
    const data = this.#data;
    data.proposing.adopt(s.path, s.face, s.becomes);
    this.asking = false;
    if (data.forms.suggest.missing) data.shows(Object.keys(s.becomes).length === 0 ? 'suggest-outputs' : 'suggest-inputs');
    else await data.forms.suggest.propose();
  }
  async fromFile(): Promise<void> {
    const path = await this.#data.app.backend.pickResourcePath(['.ovflow.json']);
    if (path !== null) await this.#fromPath(path);
  }
  async fromModel(m: Trained): Promise<void> {
    if (m.workflow !== null) await this.#fromPath(`${this.#data.overview?.path ?? ''}/${m.workflow}`.replaceAll('\\', '/'));
  }
  async #fromPath(path: string): Promise<void> {
    let found: Suggests | null = null;
    await this.#data.guard(async () => void (found = await this.#suggests(path)));
    if (found) await this.from(found);
  }
  async fromAlike(): Promise<void> {
    this.asking = false;
    await this.#data.forms.suggest.alike();
  }
}
