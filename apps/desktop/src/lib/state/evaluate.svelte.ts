// Evaluation studies in the Dataset Studio: which study is open and what
// of its results is looked at. Every number comes from the service.

import type { MeasurementReport } from '$lib/bindings/data/MeasurementReport';
import type { MeasurementRequest } from '$lib/bindings/data/MeasurementRequest';
import type { ResultDetail } from '$lib/bindings/data/ResultDetail';
import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
import type { ResultOrder } from '$lib/bindings/data/ResultOrder';
import type { ResultPage } from '$lib/bindings/data/ResultPage';
import type { StudyComparison } from '$lib/bindings/data/StudyComparison';
import type { StudyDefinition } from '$lib/bindings/data/StudyDefinition';
import type { StudyList } from '$lib/bindings/data/StudyList';
import type { StudyView } from '$lib/bindings/data/StudyView';
import type { ThresholdAnalysis } from '$lib/bindings/data/ThresholdAnalysis';
import type { ThresholdChoice } from '$lib/bindings/data/ThresholdChoice';
import type { ThresholdSubject } from '$lib/bindings/data/ThresholdSubject';
import type { WrittenReport } from '$lib/bindings/data/WrittenReport';
import type { Loose, ShownSample } from '$lib/backend/data';
import type { DataModel } from './data.svelte';
import { WorkflowChoice } from './workflow-choice.svelte';

export const RESULTS_A_PAGE = 50;

export type StudyTab = 'summary' | 'results' | 'thresholds' | 'measure' | 'compare' | 'report';
export interface EvaluatePlace {
  part: 'study' | 'new' | 'table' | 'search';
  study: string | null;
  search: string | null;
  tab: StudyTab;
  level: number;
  filters: ResultFilter[];
  order: ResultOrder;
  offset: number;
  sample: string | null;
}

export class EvaluateModel {
  readonly #data: DataModel;

  /** The workflow a new study is about. */
  readonly choice: WorkflowChoice;

  list = $state.raw<StudyList>({ studies: [], broken: [] });
  study = $state.raw<StudyView | null>(null);
  /** What “Evaluate” shows: a study, a new one, readings of a table, or a search. */
  part = $state<'study' | 'new' | 'table' | 'search'>('study');
  /** Which side of a study is looked at; the next study is looked at the same way. */
  tab = $state<StudyTab>('summary');
  /** The version the next study is about, when something led there. */
  about = $state<string | null>(null);
  level = $state(0);
  filters = $state.raw<ResultFilter[]>([]);
  order = $state<ResultOrder>('sample');
  offset = $state(0);
  page = $state.raw<ResultPage | null>(null);
  detail = $state.raw<ResultDetail | null>(null);
  shown = $state.raw<ShownSample | null>(null);
  thresholds = $state.raw<ThresholdAnalysis | null>(null);
  comparison = $state.raw<StudyComparison | null>(null);
  measurement = $state.raw<MeasurementReport | null>(null);
  report = $state.raw<WrittenReport | null>(null);

  #asked = 0;

  constructor(data: DataModel) {
    this.#data = data;
    this.choice = new WorkflowChoice(data);
  }

  reset(): void {
    this.part = 'study';
    this.tab = 'summary';
    this.about = null;
    this.list = { studies: [], broken: [] };
    this.forget();
  }
  /** No study is open. */
  forget(): void {
    this.study = null;
    this.level = 0;
    this.filters = [];
    this.offset = 0;
    this.page = null;
    this.#wanted = null;
    this.detail = null;
    this.shown = null;
    this.thresholds = null;
    this.comparison = null;
    this.measurement = null;
    this.report = null;
  }

  place(): EvaluatePlace {
    const { part, id: study, tab, level, filters, order, offset } = this;
    return { part, study, search: this.#data.optimize.id, tab, level, filters, order, offset, sample: this.detail?.sample.id ?? null };
  }
  async stand(place: EvaluatePlace): Promise<void> {
    this.part = place.part;
    this.tab = place.tab;
    if (place.part === 'search' && place.search !== null && place.search !== this.#data.optimize.id) await this.#data.optimize.open(place.search);
    if (place.study === null) return;
    if (place.study !== this.id) await this.open(place.study);
    if (place.study !== this.id) return;
    const listed = (p: Pick<EvaluatePlace, 'level' | 'filters' | 'order' | 'offset'>) => JSON.stringify([p.level, p.filters, p.order, p.offset]);
    if (listed(this) !== listed(place)) {
      ({ level: this.level, filters: this.filters, order: this.order, offset: this.offset } = place);
      await this.results();
    }
    if (place.sample !== null && place.sample !== this.detail?.sample.id) await this.look(place.sample);
  }

  readonly id = $derived(this.study?.record.id ?? null);
  readonly summary = $derived(this.study?.summary?.levels[this.level] ?? null);

  async load(): Promise<void> {
    const list = await this.#data.answer({ op: 'studies' });
    if (list) this.list = list;
  }

  async open(study: string): Promise<void> {
    const view = await this.#data.answer({ op: 'study', study });
    if (!view) return;
    this.forget();
    this.study = view;
    await this.results();
  }

  /** Writes a study down and runs it; a stopped one can go on later. */
  async create(definition: Loose<StudyDefinition>): Promise<boolean> {
    const made = await this.#data.answer({ op: 'create_study', definition }, null);
    if (!made) return false;
    this.forget();
    this.study = made;
    await this.load();
    await this.run();
    return true;
  }
  async run(): Promise<void> {
    const id = this.id;
    if (id === null) return;
    await this.#data.long('Evaluating', { op: 'run_study', study: id }, null);
    const error = this.#data.error;
    await this.load();
    // Also after it was stopped: what is done is kept.
    await this.open(id);
    if (error) this.#data.error = error;
  }
  async remove(study: string): Promise<void> {
    const list = await this.#data.answer({ op: 'delete_study', study }, null);
    if (!list) return;
    this.list = list;
    if (this.id === study) this.forget();
  }

  async results(): Promise<void> {
    const study = this.id;
    if (study === null || this.study?.summary == null) {
      this.page = null;
      return;
    }
    const turn = ++this.#asked;
    const page = await this.#data.answer({
      op: 'results',
      study,
      request: { level: this.level, filters: this.filters as Loose<ResultFilter>[], order: this.order, offset: this.offset, limit: RESULTS_A_PAGE },
    });
    if (turn === this.#asked) this.page = page;
  }
  async filter(filters: ResultFilter[]): Promise<void> {
    this.filters = filters;
    this.offset = 0;
    await this.results();
  }
  async choose(level: number): Promise<void> {
    this.level = level;
    this.offset = 0;
    this.#wanted = null;
    this.detail = null;
    this.shown = null;
    this.thresholds = null;
    await this.results();
  }
  async turn(offset: number): Promise<void> {
    this.offset = Math.max(0, offset);
    await this.results();
  }

  /** The one asked for last: the arrows go on from it, and a late answer for another is dropped. */
  #wanted: string | null = null;
  async look(sample: string): Promise<void> {
    const [study, path] = [this.id, this.#data.path];
    if (study === null || path === null) return;
    this.#wanted = sample;
    await this.#data.guard(async () => {
      const [detail, shown] = await Promise.all([
        this.#data.ask({ op: 'result', study, sample, level: this.level }),
        this.#data.api.show(path, null, { of: 'result', study, sample, level: this.level }, [], 'result'),
      ]);
      if (this.id !== study || this.#wanted !== sample) return;
      this.detail = detail;
      this.shown = shown;
    });
  }

  /** The result after or before the one that is looked at, also on the next page. */
  async step(by: 1 | -1): Promise<void> {
    const at = this.page?.results.findIndex((r) => r.sample === (this.#wanted ?? this.detail?.sample.id)) ?? -1;
    const next = this.offset + at + by;
    if (!this.page || (at < 0 && by < 0) || next < 0 || next >= this.page.total) return;
    const start = next - (next % RESULTS_A_PAGE);
    if (start !== this.offset) await this.turn(start);
    const row = this.page?.results[next - start];
    if (row) await this.look(row.sample);
  }

  async sweep(subject: ThresholdSubject, costs: { acceptance: number; rejection: number } | null): Promise<void> {
    if (this.id === null) return;
    const request = {
      subject,
      level: this.level,
      ...(costs ? { costs: { false_acceptance: costs.acceptance, false_rejection: costs.rejection } } : {}),
    };
    this.thresholds = await this.#data.answer({ op: 'thresholds', study: this.id, request });
  }
  async decide(subject: ThresholdSubject, threshold: number, reason: string): Promise<ThresholdChoice | null> {
    const id = this.id;
    if (id === null) return null;
    const choice = await this.#data.answer({ op: 'choose_threshold', study: id, request: { subject, level: this.level, threshold, reason } }, null);
    if (choice && this.study) this.study = { ...this.study, choices: [...this.study.choices, choice] };
    return choice;
  }
  async compare(second: string): Promise<void> {
    if (this.id !== null) this.comparison = await this.#data.answer({ op: 'compare_studies', first: this.id, second });
  }
  async measure(request: Loose<MeasurementRequest>): Promise<void> {
    if (this.id !== null) this.measurement = await this.#data.answer({ op: 'measurements', study: this.id, request: { level: this.level, ...request } });
  }
  /** The analyses of readings that no study made: a table as CSV. */
  async measureTable(csv: string, quantity: string, unit: string, analysis: Loose<MeasurementRequest['analysis']>): Promise<void> {
    this.measurement = await this.#data.answer({ op: 'analyze_measurements', csv, quantity, unit, analysis });
  }
  async write(format: string, extension: string, conclusion: string): Promise<void> {
    if (this.id === null) return;
    const to = await this.#data.api.pickTarget(`${this.id}-report.${extension}`);
    if (to === null) return;
    const written = await this.#data.answer({ op: 'report', study: this.id, format, to, ...(conclusion.trim() ? { conclusion: conclusion.trim() } : {}) }, null);
    this.report = written;
    if (written?.path) this.#data.notice = `The report is in ${written.path}.`;
  }
}
