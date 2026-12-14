// An experiment that is looked at (docs/experiments.md): what it changed, what
// both sides made of the same values, and what of it is taken over. The
// service runs, compares and judges; a person decides.
import type { ExperimentRun } from '$lib/bindings/ExperimentRun';
import type { RunComparison } from '$lib/bindings/RunComparison';
import type { Side } from '$lib/bindings/Side';
import type { ExperimentView } from '$lib/bindings/workbench/ExperimentView';
import type { PromotionView } from '$lib/bindings/workbench/PromotionView';
import type { AppModel } from './app.svelte';

export class ExperimentModel {
  readonly #app: AppModel;
  file = $state<string | null>(null);
  view = $state.raw<ExperimentView | null>(null);
  promotion = $state.raw<PromotionView | null>(null);
  comparison = $state.raw<RunComparison | null>(null);
  /** The changes that would be taken over, by their place in the list. */
  chosen = $state.raw<number[]>([]);
  running = $state(false);

  constructor(app: AppModel) {
    this.#app = app;
  }

  /** The last run of each side. */
  readonly last = $derived.by((): Partial<Record<Side, ExperimentRun>> => {
    const of = (side: Side) => this.view?.runs.filter((run) => run.side === side).at(-1);
    const [base, experiment] = [of('base'), of('experiment')];
    return { ...(base ? { base } : {}), ...(experiment ? { experiment } : {}) };
  });

  async open(file: string): Promise<boolean> {
    const opened = await this.#app.attempt(async () => {
      const view = await this.#app.backend.workbench({ op: 'experiment', experiment: file });
      [this.file, this.view, this.comparison, this.promotion] = [file, view, null, null];
      await this.#compare();
      await this.#judge();
    });
    if (opened) this.#app.bottomTab = 'experiment';
    return opened;
  }
  close(): void {
    [this.file, this.view, this.comparison, this.promotion] = [null, null, null, null];
    if (this.#app.bottomTab === 'experiment') this.#app.bottomTab = 'results';
  }

  async #compare(): Promise<void> {
    const { base, experiment } = this.last;
    if (this.file === null || !base || !experiment) return;
    this.comparison = await this.#app.backend.workbench({ op: 'experiment_compare', experiment: this.file, first: base.number, second: experiment.number });
  }
  async #judge(): Promise<void> {
    if (this.file === null || this.view?.workflow == null) return;
    this.promotion = await this.#app.backend.workbench({ op: 'experiment_promotion', experiment: this.file });
    this.chosen = this.promotion.promotion.changes.flatMap((change, i) => (change.state === 'ready' ? [i] : []));
  }

  /** Keeps what is not saved in a file of its own and shows the saved workflow again. */
  async setAside(): Promise<boolean> {
    const path = this.#app.doc?.path;
    if (path == null) return false;
    const to = await this.#app.backend.pickResourceSavePath(path.replace(/\.ovflow\.json$/, '.ovexp.json'), '.ovexp.json');
    if (to === null) return false;
    const name = to.split(/[\\/]/).pop()!.replace(/\.ovexp\.json$/, '');
    if (!(await this.#app.attempt(async () => void (await this.#app.backend.setAside(name, to))))) return false;
    // Only now that it is in a file: the document goes back, in one step of its history.
    await this.#app.reloadFromDisk();
    return this.open(to);
  }

  /** Both sides with the same values, one after the other, without effects. */
  async run(): Promise<void> {
    const file = this.file;
    if (file === null || this.running) return;
    this.running = true;
    await this.#app.attempt(async () => {
      for (const side of ['base', 'experiment'] as const) {
        await this.#app.backend.workbench({ op: 'experiment_run', experiment: file, side });
        if (this.file !== file) return;
      }
      this.view = await this.#app.backend.workbench({ op: 'experiment', experiment: file });
      await this.#compare();
    });
    this.running = false;
  }

  choose(index: number, on: boolean): void {
    this.chosen = on ? [...this.chosen, index].sort((a, b) => a - b) : this.chosen.filter((i) => i !== index);
  }

  /** The chosen changes, in the open workflow as one step that is not saved. */
  async takeOver(): Promise<boolean> {
    const file = this.file;
    if (file === null || this.chosen.length === 0) return false;
    let done = false;
    await this.#app.attempt(async () => {
      const now = await this.#app.backend.workbench({ op: 'experiment_promotion', experiment: file, changes: this.chosen });
      this.promotion = now;
      if (now.patch) done = await this.#app.bench.openWith(now.workflow, now.patch);
    });
    return done;
  }
}
