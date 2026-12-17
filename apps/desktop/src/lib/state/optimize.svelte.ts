// Searches for better settings in the Dataset Studio (docs/optimization.md):
// which settings of a workflow may vary, what is to become better, and what
// came of it. The service searches and judges; this shows it and passes on
// what a person decided.

import type { Adjustable } from '$lib/bindings/optimization/Adjustable';
import type { Analysis } from '$lib/bindings/optimization/Analysis';
import type { Answers } from '$lib/bindings/optimization/Answers';
import type { Chosen } from '$lib/bindings/optimization/Chosen';
import type { Definition } from '$lib/bindings/optimization/Definition';
import type { OptimizationList } from '$lib/bindings/optimization/OptimizationList';
import type { OptimizationView } from '$lib/bindings/optimization/OptimizationView';
import type { Place } from '$lib/bindings/optimization/Place';
import type { SearchDescription } from '$lib/bindings/optimization/SearchDescription';
import type { SearchParameter } from '$lib/bindings/optimization/SearchParameter';
import type { Trial } from '$lib/bindings/optimization/Trial';
import type { TrialView } from '$lib/bindings/optimization/TrialView';
import type { Values } from '$lib/bindings/optimization/Values';
import type { Literal } from '$lib/bindings/Literal';
import type { StudyComparison } from '$lib/bindings/data/StudyComparison';
import type { StudyDefinition } from '$lib/bindings/data/StudyDefinition';
import type { Loose, OptimizeAsk, OptimizeOp } from '$lib/backend/data';
import type { DataModel } from './data.svelte';

export const TRIALS_A_PAGE = 100;
const POLL_MS = 1000;

export const placeKey = (at: Place): string =>
  at.is === 'input' ? `input ${at.input}` : at.is === 'variable' ? `variable ${at.variable}` : `${at.function ? `${at.function}/` : ''}${at.node}.${at.input}`;

/** A short name rules and results can use. */
export const settingId = (at: Place): string =>
  (at.is === 'input' ? at.input : at.is === 'variable' ? at.variable : `${at.node}_${at.input}`).replace(/[^A-Za-z0-9_]/g, '_');

/** The number in a setting and the unit it has there, if it is one. */
export function numberIn(value: Literal | null): { value: number; unit?: string } | null {
  if (typeof value === 'number') return { value };
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return null;
  const { value: inner, unit } = value as Record<string, Literal>;
  return typeof inner === 'number' && typeof unit === 'string' ? { value: inner, unit } : null;
}

/** Between what a setting varies unless the person says otherwise. */
export function usualValues(a: Adjustable): Values | null {
  if (a.choices && a.choices.length > 0) return { are: 'choice', values: a.choices };
  if (a.ty === 'core.bool') return { are: 'flag' };
  const now = numberIn(a.value);
  if (!now) return null;
  const around = Math.max(Math.abs(now.value), 1);
  const integer = a.ty === 'core.int';
  const round = (v: number) => (integer ? Math.round(v) : Number(v.toPrecision(3)));
  const minimum = a.minimum ?? round(now.value >= 0 ? Math.max(0, now.value - around) : now.value - around);
  const maximum = a.maximum ?? round(now.value + around);
  if (!(maximum > minimum)) return null;
  return integer ? { are: 'integer', minimum, maximum } : { are: 'number', minimum, maximum, ...(now.unit ? { unit: now.unit } : {}) };
}

/** A setting's value in words. */
export function setting(value: Literal | null | undefined): string {
  if (value === null || value === undefined) return '—';
  const n = numberIn(value);
  if (n) return `${Number(n.value.toPrecision(5))}${n.unit ? ` ${n.unit}` : ''}`;
  return typeof value === 'string' ? value : JSON.stringify(value);
}

/** A path as a dataset keeps it: relative ones begin at its folder. */
export function inDataset(folder: string, path: string): string {
  if (/^([A-Za-z]:|[\\/])/.test(path)) return path;
  const parts = folder.replace(/[\\/]+$/, '').split(/[\\/]/);
  for (const part of path.split(/[\\/]/)) {
    if (part === '..' && parts.length > 1) parts.pop();
    else if (part !== '.' && part !== '') parts.push(part);
  }
  return parts.join('/');
}

export class OptimizeModel {
  readonly #data: DataModel;

  list = $state.raw<OptimizationList>({ optimizations: [], broken: [] });
  strategies = $state.raw<SearchDescription[]>([]);
  /** The study whose workflow is to become better, while a search is written down. */
  about = $state.raw<StudyDefinition | null>(null);
  adjustable = $state.raw<Adjustable[]>([]);
  parameters = $state.raw<SearchParameter[]>([]);

  view = $state.raw<OptimizationView | null>(null);
  trials = $state.raw<Trial[]>([]);
  total = $state(0);
  analysis = $state.raw<Analysis | null>(null);
  trial = $state.raw<TrialView | null>(null);
  comparison = $state.raw<StudyComparison | null>(null);
  chosen = $state.raw<Chosen | null>(null);

  #timer: ReturnType<typeof setTimeout> | null = null;

  constructor(data: DataModel) {
    this.#data = data;
  }

  readonly id = $derived(this.view?.record.id ?? null);
  readonly working = $derived(this.view?.status === 'running' || this.view?.status === 'stopping');
  /** The first trial, which has the settings the workflow has. */
  readonly baseline = $derived(this.trials.find((t) => t.baseline) ?? null);

  reset(): void {
    this.stopWatching();
    this.list = { optimizations: [], broken: [] };
    this.about = null;
    this.forget();
  }
  forget(): void {
    this.view = null;
    this.trials = [];
    this.total = 0;
    this.analysis = null;
    this.trial = null;
    this.comparison = null;
    this.chosen = null;
  }

  async #ask<O extends OptimizeOp>(request: OptimizeAsk<O>): Promise<Answers[O] | null> {
    let found: Answers[O] | null = null;
    await this.#data.guard(async () => {
      found = await this.#data.askOptimizer(request);
    });
    return found;
  }

  async load(): Promise<void> {
    const list = await this.#ask({ op: 'optimizations' });
    if (list) this.list = list;
  }

  // Writing a search down --------------------------------------------------

  /** Starts from a study: the same workflow on the same samples. */
  async begin(study: StudyDefinition): Promise<boolean> {
    if (study.predictions.from !== 'workflow') return false;
    const path = inDataset(this.#data.path ?? '', study.predictions.path);
    const [adjustable, strategies] = [await this.#ask({ op: 'adjustable', path }), this.strategies.length > 0 ? this.strategies : await this.#ask({ op: 'strategies' })];
    if (!adjustable || !strategies) return false;
    this.forget();
    this.adjustable = adjustable;
    this.strategies = strategies;
    this.parameters = [];
    this.about = { ...study, predictions: { ...study.predictions, path } };
    return true;
  }
  cancelDraft(): void {
    this.about = null;
  }

  vary(a: Adjustable, on: boolean): void {
    const key = placeKey(a.at);
    const others = this.parameters.filter((p) => placeKey(p.at) !== key);
    const values = on ? usualValues(a) : null;
    if (!values) {
      this.parameters = others;
      return;
    }
    let id = settingId(a.at);
    for (let n = 2; others.some((p) => p.id === id); n++) id = `${settingId(a.at)}_${n}`;
    this.parameters = [...others, { id, at: a.at, values }];
  }
  change(id: string, values: Values): void {
    this.parameters = this.parameters.map((p) => (p.id === id ? { ...p, values } : p));
  }

  async create(definition: Loose<Definition>): Promise<boolean> {
    const made = await this.#ask({ op: 'create', definition });
    if (!made) return false;
    this.about = null;
    this.forget();
    this.view = made;
    await this.load();
    await this.run();
    return true;
  }

  // What came of it --------------------------------------------------------

  async open(id: string): Promise<void> {
    this.about = null;
    this.forget();
    await this.#data.guard(() => this.#look(id));
    this.#watch();
  }
  async #look(id: string): Promise<void> {
    const [view, page] = await Promise.all([
      this.#data.askOptimizer({ op: 'optimization', optimization: id }),
      this.#data.askOptimizer({ op: 'trials', optimization: id, limit: TRIALS_A_PAGE }),
    ]);
    if (this.id !== null && this.id !== id) return;
    this.view = view;
    this.trials = page.trials;
    this.total = page.total;
    const over = view.status === 'ended' || view.status === 'stopped';
    if (over && view.done > 0) this.analysis = await this.#data.askOptimizer({ op: 'analyze', optimization: id });
  }

  /** The rest of the trials, when there are more than a page. */
  async more(): Promise<void> {
    const id = this.id;
    if (id === null || this.trials.length >= this.total) return;
    const page = await this.#ask({ op: 'trials', optimization: id, offset: this.trials.length, limit: TRIALS_A_PAGE });
    if (page && this.id === id) this.trials = [...this.trials, ...page.trials];
  }

  /** Searches until the budget is used, or goes on. The workflow file stays as it is. */
  async run(): Promise<void> {
    const id = this.id;
    if (id === null) return;
    this.#poll();
    await this.#data.work('Looking for better settings', (task) => this.#data.askOptimizer({ op: 'run', optimization: id }, task));
    const error = this.#data.error;
    this.stopWatching();
    await this.load();
    // Also after it was stopped: every trial is kept.
    if (this.id === id) await this.#data.guard(() => this.#look(id));
    if (error) this.#data.error = error;
  }
  /** Asks whoever runs it to stop, here or in another program. */
  async halt(): Promise<void> {
    if (this.id === null) return;
    const view = await this.#ask({ op: 'stop', optimization: this.id });
    if (view) this.view = view;
  }
  async extend(trials: number): Promise<void> {
    if (this.id === null) return;
    const view = await this.#ask({ op: 'extend', optimization: this.id, trials });
    if (!view) return;
    this.view = view;
    await this.run();
  }

  /** Follows a search another program runs. */
  #watch(): void {
    this.stopWatching();
    if (this.working) this.#poll();
  }
  #poll(): void {
    this.stopWatching();
    const timer = setTimeout(() => {
      const id = this.id;
      if (id === null) return;
      // The list says how far it is, as the search does.
      void Promise.all([this.#look(id), this.load()])
        // It is asked again; what a person asks for says what is wrong.
        .catch(() => undefined)
        .then(() => {
          if (this.#timer === timer && this.working) this.#poll();
        });
    }, POLL_MS);
    this.#timer = timer;
  }
  stopWatching(): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }

  async look(trial: number): Promise<void> {
    if (this.id === null) return;
    this.comparison = null;
    this.chosen = null;
    this.trial = await this.#ask({ op: 'trial', optimization: this.id, trial });
  }
  async compare(first: number, second: number): Promise<void> {
    if (this.id === null) return;
    this.comparison = await this.#ask({ op: 'compare_trials', optimization: this.id, first, second });
  }
  /** Writes down that a person chose this trial. No workflow changes. */
  async select(trial: number, reason: string): Promise<boolean> {
    const id = this.id;
    if (id === null) return false;
    this.chosen = await this.#ask({ op: 'select', optimization: id, trial, reason });
    if (this.chosen && this.view) this.view = { ...this.view, state: { ...this.view.state, selections: [...this.view.state.selections, this.chosen.selection] } };
    return this.chosen !== null;
  }
  /** Opens the workflow with the chosen settings as one unsaved change. */
  async openChosen(): Promise<void> {
    const [chosen, about] = [this.chosen, this.view?.record.definition.evaluation.predictions];
    if (!chosen || about?.from !== 'workflow') return;
    if (await this.#data.app.bench.openWith(inDataset(this.#data.path ?? '', about.path), chosen.patch)) this.#data.leave();
  }
  /** Judges the chosen settings on samples the search never saw: a study. */
  async evaluate(trial: number, partition: string): Promise<string | null> {
    const id = this.id;
    if (id === null) return null;
    const request = { op: 'evaluate' as const, optimization: id, trial, query: { condition: { is: 'partition' as const, partition } } };
    const study = await this.#data.work('Evaluating', (task) => this.#data.askOptimizer(request, task));
    return study?.record.id ?? null;
  }
  async remove(id: string): Promise<void> {
    const list = await this.#ask({ op: 'delete', optimization: id });
    if (!list) return;
    this.list = list;
    if (this.id === id) this.forget();
  }
}
