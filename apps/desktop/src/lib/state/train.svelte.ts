// Training in the Dataset Studio: experiments, the models made of them and
// the choice of samples worth a review. The service trains, proves and
// counts; this asks how far it is and shows it.

import type { Answers } from '$lib/bindings/training/Answers';
import type { Architecture } from '$lib/bindings/training/Architecture';
import type { BackendLine } from '$lib/bindings/training/BackendLine';
import type { Change } from '$lib/bindings/training/Change';
import type { Decided } from '$lib/bindings/training/Decided';
import type { Definition } from '$lib/bindings/training/Definition';
import type { EnvironmentReport } from '$lib/bindings/training/EnvironmentReport';
import type { ExperimentComparison } from '$lib/bindings/training/ExperimentComparison';
import type { ExperimentDetail } from '$lib/bindings/training/ExperimentDetail';
import type { ExperimentLine } from '$lib/bindings/training/ExperimentLine';
import type { Queue } from '$lib/bindings/training/Queue';
import type { Review } from '$lib/bindings/training/Review';
import type { SelectionLine } from '$lib/bindings/training/SelectionLine';
import type { SelectorDescription } from '$lib/bindings/training/SelectorDescription';
import type { Status } from '$lib/bindings/training/Status';
import type { TaskFit } from '$lib/bindings/training/TaskFit';
import type { Trained } from '$lib/bindings/training/Trained';
import type { TrainingTask } from '$lib/bindings/data/TrainingTask';
import type { Transfer } from '$lib/bindings/training/Transfer';
import type { Loose, TrainAsk, TrainOp } from '$lib/backend/data';
import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
import type { DataModel } from './data.svelte';

export type TrainView = 'new' | 'experiment' | 'compare' | 'model' | 'select' | 'queue' | 'computer';

const POLL_MS = 1000;
const LOG_LINES = 200;
const WORKING: ReadonlySet<Status> = new Set<Status>(['queued', 'validating', 'preparing', 'running', 'cancelling', 'exporting']);
export const working = (status: Status): boolean => WORKING.has(status);

/** What differs between two definitions, as paths the service understands. */
export function changes(from: unknown, to: unknown, path: string[] = []): Change[] {
  const plain = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
  if (JSON.stringify(from) === JSON.stringify(to)) return [];
  if (!plain(from) || !plain(to) || path.length === 2) return [{ path: path.join('.'), value: to ?? null }];
  const keys = [...new Set([...Object.keys(from), ...Object.keys(to)])];
  return keys.flatMap((k) => changes(from[k], to[k], [...path, k]));
}

type Rest<O extends TrainOp, K extends string = never> = Omit<TrainAsk<O>, 'op' | K>;

export interface TrainPlace {
  view: TrainView;
  /** The experiment, model or selection looked at. */
  about: string | null;
}
/** What the next samples are chosen for, when a study led there. */
export interface Wanted {
  study: string;
  results: ResultFilter['is'][];
}

export class TrainModel {
  readonly #data: DataModel;

  view = $state<TrainView>('new');
  backends = $state.raw<BackendLine[]>([]);
  /** By the backend, as far as it was asked. */
  environments = $state.raw<Record<string, EnvironmentReport>>({});
  selectors = $state.raw<SelectorDescription[]>([]);
  experiments = $state.raw<ExperimentLine[]>([]);
  models = $state.raw<Trained[]>([]);
  selections = $state.raw<SelectionLine[]>([]);

  // What is being written: a definition, and what it was copied from.
  version = $state<string | null>(null);
  fits = $state.raw<TaskFit[]>([]);
  architecture = $state.raw<Architecture | null>(null);
  definition = $state.raw<Definition | null>(null);
  original = $state.raw<{ id: string; definition: Definition } | null>(null);
  review = $state.raw<Review | null>(null);

  wanted = $state.raw<Wanted | null>(null);

  // What is looked at.
  detail = $state.raw<ExperimentDetail | null>(null);
  curves = $state.raw<Answers['curves']>({});
  log = $state.raw<string[]>([]);
  transfer = $state.raw<Transfer | null>(null);
  marked = $state.raw<ReadonlySet<string>>(new Set());
  comparison = $state.raw<ExperimentComparison | null>(null);
  model = $state.raw<Trained | null>(null);
  queue = $state.raw<Queue | null>(null);

  readonly anyWorking = $derived(this.experiments.some((e) => working(e.status)));

  #timer: ReturnType<typeof setTimeout> | null = null;

  constructor(data: DataModel) {
    this.#data = data;
  }

  reset(): void {
    this.stop();
    this.view = 'new';
    this.experiments = [];
    this.models = [];
    this.selections = [];
    this.fits = [];
    this.version = null;
    this.architecture = null;
    this.#written();
    this.detail = null;
    this.curves = {};
    this.log = [];
    this.transfer = null;
    this.marked = new Set();
    this.comparison = null;
    this.model = null;
    this.queue = null;
    this.wanted = null;
  }
  #written(): void {
    this.definition = null;
    this.original = null;
    this.review = null;
  }

  async #ask<O extends TrainOp>(request: TrainAsk<O>): Promise<Answers[O] | null> {
    let found: Answers[O] | null = null;
    await this.#data.guard(async () => {
      found = await this.#data.askTraining(request);
    });
    return found;
  }
  #long<O extends TrainOp>(label: string, request: TrainAsk<O>): Promise<Answers[O] | null> {
    return this.#data.work(label, (task) => this.#data.askTraining(request, task));
  }

  // Around -----------------------------------------------------------------

  /** The studio is on screen. */
  async enter(): Promise<void> {
    await this.#data.guard(async () => {
      if (this.backends.length === 0) {
        const all = await Promise.all([this.#data.askTraining({ op: 'backends' }), this.#data.askTraining({ op: 'selectors' })]);
        [this.backends, this.selectors] = all;
      }
      await this.#lists();
      // Something of it may have been annotated since.
      if (this.view === 'queue' && this.queue) this.queue = await this.#data.askTraining({ op: 'queue', selection: this.queue.selection.id });
    });
    this.#watch();
  }
  place(): TrainPlace {
    const about = { experiment: this.detail?.experiment.id, model: this.model?.id, queue: this.queue?.selection.id } as Partial<Record<TrainView, string>>;
    return { view: this.view, about: about[this.view] ?? null };
  }
  async stand({ view, about }: TrainPlace): Promise<void> {
    const open: Partial<Record<TrainView, (id: string) => Promise<void>>> = { experiment: (id) => this.open(id), model: (id) => this.show(id), queue: (id) => this.openQueue(id) };
    const again = open[view];
    if (again && about !== null) await again(about);
    else this.view = again || (view === 'compare' && !this.comparison) ? 'new' : view;
  }
  /** It is not any more: nobody has to be told how far anything is. */
  stop(): void {
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
  }
  async #lists(): Promise<void> {
    const all = await Promise.all([this.#data.askTraining({ op: 'experiments' }), this.#data.askTraining({ op: 'models' }), this.#data.askTraining({ op: 'selections' })]);
    [this.experiments, this.models, this.selections] = all;
  }

  /** Asks again while something is at work, here or in another program. */
  #watch(): void {
    this.stop();
    if (!this.anyWorking) return;
    const timer = setTimeout(() => void this.#again(timer), POLL_MS);
    this.#timer = timer;
  }
  async #again(timer: ReturnType<typeof setTimeout>): Promise<void> {
    try {
      await this.#lists();
      if (this.detail) await this.#look(this.detail.experiment.id);
    } catch {
      // It is asked again; what a person asks for says what is wrong.
    }
    if (this.#timer === timer) this.#watch();
  }

  async computer(backend: string): Promise<void> {
    this.view = 'computer';
    await this.#environment(backend);
  }
  async #environment(backend: string): Promise<void> {
    const found = await this.#ask({ op: 'environment', backend });
    if (found) this.environments = { ...this.environments, [backend]: found };
  }

  // Writing an experiment down ---------------------------------------------

  async begin(version: string): Promise<void> {
    this.version = version;
    this.#written();
    this.fits = (await this.#ask({ op: 'tasks', version })) ?? [];
  }
  async outline(task: TrainingTask, architecture: string | null): Promise<void> {
    if (this.version === null) return;
    const made = await this.#ask({ op: 'outline', task, version: this.version, ...(architecture ? { architecture } : {}) });
    if (!made) return;
    // What was chosen about the data and the name stays.
    const before = this.definition;
    await this.#write(before && before.data.task === task ? { ...made, name: before.name, data: before.data } : made);
  }
  async #write(definition: Definition): Promise<void> {
    const { backend, architecture } = definition;
    if (this.architecture?.id !== architecture) this.architecture = await this.#ask({ op: 'architecture', backend, architecture });
    this.definition = definition;
    this.review = null;
    if (!this.environments[backend]) await this.#environment(backend);
  }
  change(part: Partial<Definition>): void {
    if (!this.definition) return;
    this.definition = { ...this.definition, ...part };
    this.review = null;
  }
  async check(): Promise<void> {
    const definition = this.definition;
    if (!definition) return;
    const found = await this.#long('Preparing images', { op: 'review', definition: definition as Loose<Definition>, thorough: true });
    if (this.definition === definition) this.review = found;
  }
  /** Writes it down and, with `start`, trains. */
  async create(start: boolean): Promise<void> {
    const definition = this.definition;
    if (!definition) return;
    const from = this.original;
    const made = from
      ? await this.#ask({ op: 'duplicate', experiment: from.id, changes: changes(from.definition, definition) as Loose<Change>[] })
      : await this.#ask({ op: 'create', definition: definition as Loose<Definition> });
    if (!made) return;
    this.#written();
    await this.open(made.experiment.id);
    if (start) await this.start();
  }
  /** The experiment as the beginning of another one, or of its own continuation. */
  async copy(resume: string | null = null): Promise<void> {
    const source = this.detail?.experiment;
    if (!source) return;
    const definition = source.definition;
    await this.begin(definition.data.version);
    this.view = 'new';
    this.original = { id: source.id, definition };
    await this.#write(resume === null ? definition : { ...definition, resume: { experiment: source.id, checkpoint: resume } });
  }
  /** Makes an experiment of a configuration file. */
  async repeat(): Promise<void> {
    const file = await this.#data.api.pickFile('Training configuration', ['json']);
    if (file === null) return;
    const configuration = await this.#ask({ op: 'read_configuration', file });
    if (!configuration) return;
    const made = await this.#ask({ op: 'repeat', configuration: configuration as TrainAsk<'repeat'>['configuration'] });
    if (made) await this.open(made.experiment.id);
  }

  // One experiment -----------------------------------------------------------

  async open(experiment: string): Promise<void> {
    this.view = 'experiment';
    this.transfer = null;
    if (this.detail?.experiment.id !== experiment) {
      this.detail = null;
      this.curves = {};
      this.log = [];
    }
    await this.#data.guard(async () => {
      await this.#lists();
      await this.#look(experiment);
    });
    this.#watch();
  }
  async #look(experiment: string): Promise<void> {
    const [detail, curves, log] = await Promise.all([
      this.#data.askTraining({ op: 'experiment', experiment }),
      this.#data.askTraining({ op: 'curves', experiment }),
      this.#data.askTraining({ op: 'log', experiment, lines: LOG_LINES }),
    ]);
    if (this.detail && this.detail.experiment.id !== experiment) return;
    this.detail = detail;
    this.curves = curves;
    this.log = log;
  }
  async start(): Promise<void> {
    const id = this.detail?.experiment.id;
    if (id === undefined) return;
    await this.#ask({ op: 'start', experiment: id });
    const refused = this.#data.error;
    await this.open(id);
    if (!refused) return;
    this.#data.error = refused;
    // What would leave this computer, for the person to decide about.
    if (refused.kind === 'transfer-not-allowed') this.transfer = await this.#long('Preparing images', { op: 'transfer', experiment: id });
  }
  async allowTransfer(): Promise<void> {
    const id = this.detail?.experiment.id;
    if (id === undefined) return;
    if (await this.#long('Writing it down', { op: 'transfer', experiment: id, allow: true })) await this.start();
  }
  async cancel(experiment: string): Promise<void> {
    if (await this.#ask({ op: 'cancel', experiment })) await this.open(experiment);
  }
  async deleteCheckpoint(file: string): Promise<void> {
    const id = this.detail?.experiment.id;
    if (id !== undefined && (await this.#ask({ op: 'delete_checkpoint', experiment: id, file }))) await this.open(id);
  }
  async remove(experiment: string): Promise<void> {
    await this.#ask({ op: 'delete_experiment', experiment });
    if (this.#data.error) return;
    if (this.detail?.experiment.id === experiment) {
      this.detail = null;
      this.view = 'new';
    }
    await this.#data.guard(() => this.#lists());
  }
  async sweep(request: Rest<'sweep', 'experiment'>): Promise<void> {
    const id = this.detail?.experiment.id;
    if (id === undefined) return;
    const made = await this.#ask({ op: 'sweep', experiment: id, ...request } as TrainAsk<'sweep'>);
    if (!made) return;
    this.marked = new Set(made);
    this.#data.notice = `${made.length} experiments were created and selected. None has been started.`;
    await this.#data.guard(() => this.#lists());
  }
  /** Trains what is marked and has not run; the service does one after the other. */
  async startMarked(): Promise<void> {
    for (const e of this.experiments.filter((e) => this.marked.has(e.id) && e.status === 'draft')) {
      if ((await this.#ask({ op: 'start', experiment: e.id })) === null) return;
    }
    await this.enter();
  }
  async configuration(): Promise<void> {
    const id = this.detail?.experiment.id;
    if (id === undefined) return;
    const to = await this.#data.api.pickTarget(`${id}.ovtraining.json`);
    if (to === null) return;
    if (await this.#ask({ op: 'configuration', experiment: id, to })) this.#data.notice = `The configuration is in ${to}.`;
  }

  // Several ------------------------------------------------------------------

  mark(experiment: string): void {
    const next = new Set(this.marked);
    if (!next.delete(experiment)) next.add(experiment);
    this.marked = next;
  }
  async compare(): Promise<void> {
    const found = await this.#long('Comparing', { op: 'compare', experiments: [...this.marked].sort() });
    if (!found) return;
    this.comparison = found;
    this.view = 'compare';
  }
  async report(experiments: string[]): Promise<void> {
    const to = await this.#data.api.pickTarget(`${experiments.join('-')}-report.md`);
    if (to !== null && (await this.#long('Writing the report', { op: 'report', experiments, to })) !== null) this.#data.notice = `The report is in ${to}.`;
  }

  // Models -------------------------------------------------------------------

  async show(model: string): Promise<void> {
    await this.#made(await this.#ask({ op: 'model', model }));
  }
  async #made(model: Trained | null): Promise<void> {
    if (!model) return;
    this.model = model;
    this.view = 'model';
    await this.#data.guard(() => this.#lists());
  }
  async export(request: Rest<'export', 'experiment'>): Promise<void> {
    const id = this.detail?.experiment.id;
    if (id !== undefined) await this.#made(await this.#long('Exporting', { op: 'export', experiment: id, ...request } as TrainAsk<'export'>));
  }
  async variant(variant: string): Promise<void> {
    if (this.model) await this.#made(await this.#long(`Making ${variant}`, { op: 'variant', model: this.model.id, variant }));
  }
  async verify(): Promise<void> {
    if (this.model) await this.#made(await this.#long('Proving', { op: 'verify', model: this.model.id }));
  }
  async evaluate(partition: string): Promise<void> {
    const model = this.model?.id;
    if (model === undefined) return;
    const done = await this.#long('Evaluating', { op: 'evaluate', model, query: { condition: { is: 'partition', partition } } });
    if (done) await this.show(model);
  }
  async decide(op: 'approve' | 'retire', note: string): Promise<void> {
    if (this.model) await this.#made(await this.#ask({ op, model: this.model.id, note }));
  }
  async removeModel(model: string): Promise<void> {
    await this.#ask({ op: 'delete_model', model });
    if (this.#data.error) return;
    this.model = null;
    this.view = 'new';
    await this.#data.guard(() => this.#lists());
  }
  /** A file of the dataset's folder, for the rest of the application. */
  #place(file: string): string {
    return `${this.#data.overview?.path ?? ''}/${file}`.replaceAll('\\', '/');
  }
  /** The workflow that runs the model, in the graph. */
  async openWorkflow(): Promise<void> {
    const workflow = this.model?.workflow;
    if (!workflow) return;
    this.#data.leave();
    await this.#data.app.bench.open(this.#place(workflow));
  }
  /** The model in the Model Manager, like any other. */
  async manage(): Promise<void> {
    const resource = this.model?.resource;
    if (!resource) return;
    const app = this.#data.app;
    await this.#data.guard(async () => {
      app.resources.shown = await app.backend.inspectResource(this.#place(resource));
      app.bottomTab = 'resources';
      this.#data.leave();
    });
  }

  // Which samples next ---------------------------------------------------------

  async select(request: Rest<'select'>): Promise<void> {
    await this.#queued(await this.#long('Looking at samples', { op: 'select', ...request } as TrainAsk<'select'>));
  }
  async openQueue(selection: string): Promise<void> {
    await this.#queued(await this.#ask({ op: 'queue', selection }));
  }
  async #queued(queue: Queue | null): Promise<void> {
    if (!queue) return;
    this.queue = queue;
    this.view = 'queue';
    await this.#data.guard(() => this.#lists());
  }
  async judge(samples: string[], decided: Decided | null): Promise<void> {
    const selection = this.queue?.selection.id;
    if (selection !== undefined) await this.#queued(await this.#ask({ op: 'decide', selection, samples, decided }));
  }
  /** What the model says of the chosen samples, as proposals. */
  async propose(): Promise<void> {
    const selection = this.queue?.selection.id;
    if (selection === undefined) return;
    const done = await this.#long('Storing proposals', { op: 'propose', selection });
    await this.#queued(done);
    if (done) await this.#data.refresh();
  }
  async removeSelection(selection: string): Promise<void> {
    await this.#ask({ op: 'delete_selection', selection });
    if (this.#data.error) return;
    if (this.queue?.selection.id === selection) this.queue = null;
    this.view = 'select';
    await this.#data.guard(() => this.#lists());
  }
  /** One sample of the queue, to annotate it. */
  async annotate(sample: string): Promise<void> {
    const queue = this.queue;
    const open = queue?.selection.chosen.filter((c, i) => c.sample === sample || queue.waiting[i] === 'open' || queue.waiting[i] === 'deferred').map((c) => c.sample);
    await this.#data.annotateAmong(sample, [{ is: 'listed', samples: open ?? [sample] }]);
  }
}
