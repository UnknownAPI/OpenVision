// An experiment that is looked at (docs/experiments.md): what it changed, what
// both sides made of the same values, and what of it is taken over. The
// service runs, compares and judges; a person decides.
import type { ExperimentRun } from '$lib/bindings/ExperimentRun';
import type { RunComparison } from '$lib/bindings/RunComparison';
import type { Side } from '$lib/bindings/Side';
import type { ExperimentView } from '$lib/bindings/workbench/ExperimentView';
import type { PromotionView } from '$lib/bindings/workbench/PromotionView';
import type { ExperimentList } from '$lib/bindings/workbench/ExperimentList';
import type { RecordedFile } from '$lib/bindings/RecordedFile';
import type { AppModel } from './app.svelte';

/** A file the last runs read, on each side. */
export interface UsedFile {
  path: string;
  base: RecordedFile | null;
  experiment: RecordedFile | null;
  /** Both sides read it, and not the same content. */
  differs: boolean;
}

const folderOf = (path: string) => path.replace(/[\\/][^\\/]*$/, '');

export class ExperimentModel {
  readonly #app: AppModel;
  file = $state<string | null>(null);
  view = $state.raw<ExperimentView | null>(null);
  promotion = $state.raw<PromotionView | null>(null);
  comparison = $state.raw<RunComparison | null>(null);
  /** The changes that would be taken over, by their place in the list. */
  chosen = $state.raw<number[]>([]);
  running = $state(false);
  /** Old experiments of the folder, while they are looked at to be cleaned up. */
  older = $state.raw<ExperimentList | null>(null);
  /** The folder they are of. */
  olderIn = $state<string | null>(null);
  /** Those chosen to be deleted, by their path in the folder. */
  picked = $state.raw<string[]>([]);
  /** The question before they are deleted is open. */
  confirming = $state(false);

  constructor(app: AppModel) {
    this.#app = app;
  }

  /** The last run of each side. */
  readonly last = $derived.by((): Partial<Record<Side, ExperimentRun>> => {
    const of = (side: Side) => this.view?.runs.filter((run) => run.side === side).at(-1);
    const [base, experiment] = [of('base'), of('experiment')];
    return { ...(base ? { base } : {}), ...(experiment ? { experiment } : {}) };
  });

  /**
   * The files the last run of each side read (images, models, calibrations),
   * as the experiment keeps them: what it used, with size and hash.
   */
  readonly files = $derived.by((): UsedFile[] => {
    const all = new Map<string, UsedFile>();
    for (const side of ['base', 'experiment'] as const) {
      for (const file of this.last[side]?.files ?? []) {
        const entry = all.get(file.path) ?? { path: file.path, base: null, experiment: null, differs: false };
        entry[side] = file;
        all.set(file.path, entry);
      }
    }
    for (const entry of all.values()) entry.differs = !!entry.base && !!entry.experiment && (entry.base.bytes !== entry.experiment.bytes || (entry.base.hash ?? '') !== (entry.experiment.hash ?? ''));
    return [...all.values()].sort((a, b) => Number(b.differs) - Number(a.differs) || a.path.localeCompare(b.path));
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
    if (this.#app.bottomTab === 'experiment' && this.older === null) this.#app.bottomTab = 'results';
  }

  /** Reads the experiment again, after its copy was kept from its own tab. */
  async reopen(): Promise<void> {
    const file = this.file;
    if (file === null) return;
    await this.#app.attempt(async () => {
      const view = await this.#app.backend.workbench({ op: 'experiment', experiment: file });
      if (this.file !== file) return;
      this.view = view;
      await this.#compare();
      await this.#judge();
    });
  }

  /** Opens the copy as a document of its own, to change it in the graph. */
  async edit(): Promise<boolean> {
    if (this.file === null) return false;
    return (await this.#app.bench.openExperiment(this.file)) !== null;
  }

  /** The experiments of the project folder (or of the document's), to clean up old ones. */
  async listOlder(): Promise<boolean> {
    const place = this.#app.bench.project.folder ?? this.#app.doc?.path ?? this.file;
    if (!place) {
      this.#app.notice = 'Open a folder or a saved workflow to see its experiments.';
      return false;
    }
    const folder = place === this.#app.bench.project.folder ? place : folderOf(place);
    const listed = await this.#app.attempt(async () => {
      this.older = await this.#app.backend.workbench({ op: 'experiments', folder });
      this.olderIn = folder;
      [this.picked, this.confirming] = [[], false];
    });
    if (listed) this.#app.bottomTab = 'experiment';
    return listed;
  }
  closeOlder(): void {
    [this.older, this.olderIn, this.picked, this.confirming] = [null, null, [], false];
    if (this.#app.bottomTab === 'experiment' && this.view === null) this.#app.bottomTab = 'results';
  }
  pick(path: string, on: boolean): void {
    this.picked = on ? [...new Set([...this.picked, path])].sort() : this.picked.filter((p) => p !== path);
    this.confirming = false;
  }

  /** Deletes the chosen experiment files of the folder, after the question named them. */
  async removePicked(): Promise<boolean> {
    const folder = this.olderIn;
    if (folder === null || this.picked.length === 0) return false;
    const paths = this.picked;
    const done = await this.#app.attempt(async () => {
      this.older = await this.#app.backend.workbench({ op: 'experiment_delete', folder, paths });
    });
    this.confirming = false;
    if (!done) return false;
    this.picked = [];
    const gone = (this.older?.deleted ?? []).map((path) => `${folder}/${path}`.replaceAll('\\', '/'));
    if (this.file !== null && gone.includes(this.file.replaceAll('\\', '/'))) {
      [this.file, this.view, this.comparison, this.promotion] = [null, null, null, null];
    }
    this.#app.notice = `Deleted ${paths.length === 1 ? paths[0] : `${paths.length} experiments`}.`;
    return true;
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
