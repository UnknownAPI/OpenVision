// The window: the documents open in it, which of them one works on, and what
// belongs to no document (how the window looks, the studios, the tasks).
//
// Each document is an `AppModel` with a session of its own in the backend, its
// undo steps, its runs and its place. Opening a file never takes the place of
// work on another one.
import type { Leaving } from './confirm.svelte';
import { untrack } from 'svelte';
import type { Backend } from '$lib/backend/api';
import { AssistantModel } from '$lib/assistant/assistant.svelte';
import type { Catalog } from '$lib/bindings/Catalog';
import type { Fragment } from '$lib/bindings/Fragment';
import type { Patch } from '$lib/bindings/data/Patch';
import { fileName } from '$lib/format';
import { AppModel } from '$lib/state/app.svelte';
import { DataModel } from '$lib/state/data.svelte';
import { StudioModel } from '$lib/state/studio.svelte';
import { TasksModel } from '$lib/state/tasks.svelte';
import { list, orNull, Shelf, small, soon, text, type Small } from './kept';
import { VersionsModel } from '$lib/versions/versions.svelte';
import { LearnModel } from '$lib/learn/learn.svelte';
import { LibraryModel } from './library.svelte';
import { insideOf, ProjectModel } from './project.svelte';
import { Way } from './way.svelte';
import { ShellModel, type Theme } from './shell.svelte';

const SYSTEM_DARK = globalThis.matchMedia?.('(prefers-color-scheme: dark)');

/** What a person is asked before work that is in no file is given up; `null`: nothing happens. */
export interface Unsaved {
  model: AppModel;
  name: string;
  answer: (what: 'save' | 'lose' | null) => void;
}

/** What was open in a folder; without a folder, in a window that had none. */
interface Open {
  documents: string[];
  active: string | null;
  beside: string | null;
  memory: Record<string, Small>;
}
const path = text(4000);
const PROJECTS = new Shelf<Open>(
  'openvision.projects',
  1,
  { documents: list(path, 40), active: orNull(path), beside: orNull(path), memory: small },
  { documents: [], active: null, beside: null, memory: {} },
  20,
);

export class Workbench {
  readonly backend: Backend;
  /** In the order of their tabs. */
  documents = $state.raw<AppModel[]>([]);
  /** What the first and, when there are two beside each other, the second place show. */
  panes = $state.raw<[AppModel] | [AppModel, AppModel]>([] as never);
  /** The place one works in: the panels show its document. */
  focus = $state<0 | 1>(0);
  readonly active: AppModel = $derived(this.panes[this.focus] ?? this.panes[0]);

  catalog = $state.raw<Catalog | null>(null);
  /** Copied nodes paste into any document of the window. */
  clipboard = $state.raw<Fragment | null>(null);
  readonly shell = new ShellModel();
  /** What this person likes of the node library. */
  readonly library = new LibraryModel();
  readonly studio: StudioModel = new StudioModel(() => this.active);
  readonly data: DataModel = new DataModel(() => this.active);
  readonly tasks: TasksModel = new TasksModel(() => this.active);
  /** What of the folder is not committed, and what was before. */
  readonly versions: VersionsModel = new VersionsModel(this);
  /** Where one was, to go back to. */
  readonly way: Way = new Way(this);
  /** What explains something, and the tutorial one does. */
  readonly learn: LearnModel;
  /** The folder one works in, and its files. */
  readonly project: ProjectModel = new ProjectModel(this);
  /** The engineering assistant: at the place of the properties while it is open. */
  readonly assistant: AssistantModel = new AssistantModel(this);
  /** A contributed place that is shown (`places` of the registry), when none of the others is. */
  elsewhere = $state<string | null>(null);

  #systemDark = $state(SYSTEM_DARK?.matches ?? true);
  /** The theme that is shown. */
  readonly theme: Theme = $derived(this.shell.appearance === 'system' ? (this.#systemDark ? 'dark' : 'light') : this.shell.appearance);
  #started = false;

  constructor(backend: Backend, first?: AppModel) {
    this.backend = backend;
    const model = first ?? new AppModel(backend, this);
    this.documents = [model];
    this.panes = [model];
    this.learn = new LearnModel(this);
    SYSTEM_DARK?.addEventListener?.('change', (event) => (this.#systemDark = event.matches));
    $effect.root(() => {
      $effect(() => {
        const now = JSON.stringify([this.project.folder, this.#open()]);
        if (untrack(() => this.#started) && now) this.#soon();
      });
    });
  }

  #open(): Omit<Open, 'memory'> {
    const files = this.documents.flatMap((model) => model.doc?.path ?? []);
    return { documents: files, active: this.active.doc?.path ?? null, beside: this.panes[1] ? (this.panes[1 - this.focus]?.doc?.path ?? null) : null };
  }
  #soon(): void {
    soon('openvision.projects', () => PROJECTS.put(this.project.folder ?? '', { ...this.#open(), memory: this.project.memory.all() }));
  }

  /** Reads what is open in the backend, and opens again what was open the last time. */
  async start(): Promise<void> {
    this.backend.onLeaving((about) => this.mayClose(about));
    const [first, ...others] = await this.backend.documents.list().catch(() => [0]);
    const model = this.documents[0]!;
    model.attach(first ?? 0);
    await model.init();
    for (const id of others) {
      const other = this.#model(id);
      await other.init();
      this.documents = [...this.documents, other];
    }
    // Started with a file, the window is for that file.
    if (others.length === 0 && model.blank) await this.#restore();
    else this.#enterFolderOf(model);
    this.#started = true;
  }

  /** A file of a folder one has worked in brings that folder along. */
  #enterFolderOf(model: AppModel): void {
    const file = model.doc?.path ?? null;
    const folder = PROJECTS.names().find((name) => name !== '' && insideOf(name, file) !== null);
    if (folder === undefined) return;
    this.project.memory.replace(PROJECTS.get(folder)?.memory ?? {});
    this.project.folder = folder;
  }

  async #restore(): Promise<void> {
    const last = PROJECTS.names()[0];
    const was = last === undefined ? null : PROJECTS.get(last);
    if (last === undefined || !was) return;
    this.project.memory.replace(was.memory);
    if (last !== '') this.project.folder = last;
    const gone: string[] = [];
    for (const file of was.documents) if (!(await this.open(file, { quiet: true }))) gone.push(file);
    const at = (file: string | null) => this.documents.find((model) => file !== null && model.doc?.path === file);
    const [active, beside] = [at(was.active), at(was.beside)];
    if (active) this.show(active);
    if (active && beside && beside !== active) this.panes = [active, beside];
    if (gone.length > 0) this.active.notice = `No longer there or not readable: ${gone.map(fileName).join(', ')}`;
  }

  /** The folder one works in. What was open in it is kept; what is open now stays. */
  async enter(folder: string): Promise<void> {
    const was = PROJECTS.get(folder);
    this.project.memory.replace(was?.memory ?? {});
    this.project.folder = folder;
    this.#soon();
    await this.project.load();
  }

  #model(id: number): AppModel {
    const model = new AppModel(this.backend.documents.at(id), this);
    model.attach(id);
    return model;
  }

  /** Shows a document where one works, or goes to where it is shown. */
  show(model: AppModel): void {
    if (model !== this.active) this.way.leaving();
    const there = this.panes.indexOf(model);
    if (there >= 0) this.focus = there as 0 | 1;
    else this.panes = this.panes.map((other, i) => (i === this.focus ? model : other)) as typeof this.panes;
    this.studio.leave();
    this.data.leave();
    this.learn.center = false;
  }

  /** The next one, or the one before. */
  turn(by: 1 | -1): void {
    const { documents } = this;
    const at = documents.indexOf(this.active);
    const next = documents[(at + by + documents.length) % documents.length];
    if (next) this.show(next);
  }

  /** Moves a tab to another place in the row. */
  move(model: AppModel, to: number): void {
    const others = this.documents.filter((other) => other !== model);
    this.documents = [...others.slice(0, to), model, ...others.slice(to)];
  }

  /**
   * Does `what` in a document of its own: in the one shown when it is empty,
   * otherwise in a new one, which goes away again when it fails.
   */
  async #place(what: (model: AppModel) => Promise<boolean>, quiet = false): Promise<AppModel | null> {
    const before = this.active;
    if (before.blank) {
      const done = await what(before);
      if (!done && quiet) before.error = null;
      return done ? before : null;
    }
    const id = await this.backend.documents.add();
    const model = this.#model(id);
    if (await what(model)) {
      this.documents = [...this.documents, model];
      this.show(model);
      return model;
    }
    if (!quiet) before.error = model.error;
    model.dispose();
    await this.backend.documents.close(id);
    return null;
  }

  /** Opens a file, or asks for one. A file that is open already is shown. */
  async open(file?: string, options: { quiet?: boolean } = {}): Promise<AppModel | null> {
    const wanted = file ?? (await this.backend.pickOpenPath());
    if (!wanted) return null;
    const there = await this.#openAlready(wanted);
    if (there) {
      this.show(there);
      return there;
    }
    return this.#place((model) => model.open(wanted), options.quiet);
  }

  async #openAlready(file: string): Promise<AppModel | null> {
    const id = await this.backend.documents.of(file).catch(() => null);
    return id === null ? null : (this.documents.find((model) => model.id === id) ?? null);
  }

  /**
   * The copy of an experiment as a document of its own (docs/experiments.md):
   * edited like any workflow, with its own undo steps and runs, and kept in
   * its experiment file; the workflow it began from is never written.
   */
  async openExperiment(file: string): Promise<AppModel | null> {
    let id: number | null = null;
    if (!(await this.active.attempt(async () => void (id = await this.backend.documents.openExperiment(file))))) return null;
    const there = this.documents.find((model) => model.id === id);
    if (there) {
      this.show(there);
      return there;
    }
    const model = this.#model(id!);
    await model.init();
    this.documents = [...this.documents, model];
    this.show(model);
    return model;
  }

  async newDocument(): Promise<void> {
    if (this.active.blank) return;
    await this.#place((model) => model.refresh());
  }

  async newFromTemplate(): Promise<void> {
    const files = await this.active.templateFiles();
    if (files) await this.#place((model) => model.startFrom(files.template, files.target));
  }

  /** Opens a file with a change that is not saved, for the person to look at. */
  async openWith(file: string, patch: Patch): Promise<boolean> {
    const there = await this.#openAlready(file);
    if (!there) return (await this.#place((model) => model.openWith(file, patch))) !== null;
    this.show(there);
    return there.applyPatch(patch);
  }

  unsaved = $state.raw<Unsaved | null>(null);
  /** Whether something else may take the place of the document: nothing unsaved is in it, it was saved now, or a person gives it up. */
  async mayLeave(model: AppModel): Promise<boolean> {
    const changed = () => !!(model.doc?.dirty || model.doc?.layout_dirty);
    if (!changed() || model.blank) return true;
    this.unsaved?.answer(null);
    const answer = await new Promise<'save' | 'lose' | null>((resolve) => {
      this.unsaved = {
        model,
        name: fileName(model.doc?.path ?? null),
        answer: (what) => {
          this.unsaved = null;
          resolve(what);
        },
      };
    });
    if (answer !== 'save') return answer === 'lose';
    await model.save();
    // No file was chosen, or it could not be written: the work stays.
    return !changed();
  }

  /** The window is to close: what would be lost, until it is answered. */
  leaving = $state.raw<(Leaving & { answer: (what: 'save' | 'lose' | null) => void }) | null>(null);

  async mayClose(about: Leaving): Promise<boolean> {
    this.leaving?.answer(null);
    const answer = await new Promise<'save' | 'lose' | null>((resolve) => {
      this.leaving = { ...about, answer: (what) => ((this.leaving = null), resolve(what)) };
    });
    if (answer !== 'save') return answer === 'lose';
    for (const model of this.documents) {
      if (!model.doc?.dirty && !model.doc?.layout_dirty) continue;
      await model.save();
      // Not saved: no file was chosen, or it could not be written. The window stays.
      if (model.doc?.dirty || model.doc?.layout_dirty) return false;
    }
    if (!about.unsaved.includes('the calibration project')) return true;
    await this.studio.saveProject();
    return !this.studio.view?.modified;
  }

  /** Closes a document; asks when something would be lost. */
  async close(model: AppModel = this.active): Promise<boolean> {
    if (!(await this.mayLeave(model))) return false;
    if (this.documents.length === 1) {
      if (model.blank) return false;
      const empty = this.#model(await this.backend.documents.add());
      await empty.refresh();
      this.documents = [...this.documents, empty];
    }
    const at = this.documents.indexOf(model);
    const left = this.documents.filter((other) => other !== model);
    const next = left[Math.min(at, left.length - 1)]!;
    const there = this.panes.indexOf(model);
    if (there >= 0) {
      const free = left.filter((other) => !this.panes.includes(other));
      // With two beside each other the other one stays and takes the window.
      this.panes = this.panes.length === 2 ? [this.panes[1 - there]!] : [free.includes(next) ? next : (free[0] ?? next)];
      this.focus = 0;
    }
    this.documents = left;
    model.dispose();
    if (model.id !== null) await this.backend.documents.close(model.id);
    return true;
  }

  /** Two documents beside each other: this one at the side where one does not work. */
  split(model?: AppModel): void {
    if (this.panes.length === 2) {
      this.panes = [this.active];
      this.focus = 0;
      return;
    }
    const other = model && model !== this.active ? model : this.documents.find((m) => m !== this.active);
    if (other) this.panes = [this.active, other];
  }

  setTheme(appearance: Theme | 'system'): void {
    this.shell.appearance = appearance;
  }
}
