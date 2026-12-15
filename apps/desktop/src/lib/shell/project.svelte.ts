// The folder one works in. Its files come from the project index of the
// service (docs/projects.md), which `ov project` and agents ask too: nothing is
// listed, sorted into kinds or checked here.
import type { Category } from '$lib/bindings/Category';
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
import type { RenamePlan } from '$lib/bindings/RenamePlan';
import type { Reference } from '$lib/bindings/Reference';
import type { Usage } from '$lib/bindings/workbench/Usage';
import { toBackendError } from '$lib/backend/api';
import { Memory } from './kept';
import type { Workbench } from './workbench.svelte';

/** As many as one answer holds; what is beyond is found by searching. */
const MOST = 500;

export const join = (folder: string, path: string) => `${folder.replace(/[\\/]+$/, '')}/${path}`;

/** `file` from `folder`, with `/`; `null` when it is not in it. */
export function insideOf(folder: string, file: string | null): string | null {
  if (file === null) return null;
  const plain = (path: string) => path.replace(/\\/g, '/').replace(/^\/\/\?\//, '').replace(/\/+$/, '');
  const [around, path] = [plain(folder), plain(file)];
  return path.toLowerCase().startsWith(`${around.toLowerCase()}/`) ? path.slice(around.length + 1) : null;
}

export class ProjectModel {
  readonly #bench: Workbench;
  folder = $state<string | null>(null);
  readonly memory = new Memory();
  /** What the service found for `query`; `null` before the first answer. */
  entries = $state.raw<ProjectEntry[] | null>(null);
  /** Every entry, without a search: what quick opening looks through. */
  all = $state.raw<ProjectEntry[]>([]);
  total = $state(0);
  truncated = $state(false);
  loading = $state(false);
  error = $state<string | null>(null);
  query = $state('');
  category = $state<Category | null>(null);
  problems = $state(false);
  /** The file whose users are shown, and they. */
  usage = $state.raw<{ path: string; usage: Usage } | null>(null);
  /** The file to bring into sight; asked for again, it is another object. */
  sought = $state.raw<{ path: string } | null>(null);
  /** A file that is being given another name, and what the service says of that. */
  renaming = $state<{ path: string; to: string; plan: RenamePlan | null } | null>(null);
  #ticket = 0;
  #asked = 0;

  constructor(bench: Workbench) {
    this.#bench = bench;
  }

  /** The name of the folder, as a person says it. */
  readonly name: string = $derived(this.folder?.split(/[\\/]/).filter(Boolean).pop() ?? '');

  async choose(): Promise<void> {
    const folder = await this.#bench.backend.pickFolder();
    if (folder) await this.#bench.enter(folder);
  }

  /** Asks again. Files that did not change are not read again by the service. */
  async load(): Promise<void> {
    const folder = this.folder;
    if (folder === null) return;
    const ticket = ++this.#ticket;
    this.loading = true;
    const { query: text, category, problems } = this;
    const asked = { text, problems, offset: 0, limit: MOST, ...(category ? { category } : {}) };
    try {
      const page = await this.#bench.backend.workbench({ op: 'project', folder, query: asked });
      // A later question is the one that counts.
      if (ticket !== this.#ticket) return;
      this.entries = page.entries;
      this.total = page.total;
      this.truncated = page.truncated;
      if (!text && !category && !problems) this.all = page.entries;
      this.error = null;
    } catch (error) {
      if (ticket !== this.#ticket) return;
      this.entries = [];
      this.total = 0;
      this.error = toBackendError(error).message;
    } finally {
      if (ticket === this.#ticket) this.loading = false;
    }
  }

  /** What names files that are not there when the folder is copied elsewhere. */
  readonly tied: ProjectEntry[] = $derived(this.all.filter((entry) => entry.references.some((r) => r.outside)));

  /** Makes a new file of the folder and opens it where it is worked on. Says why when it cannot. */
  async create(kind: 'workflow' | 'dataset', name: string): Promise<string | null> {
    const folder = this.folder;
    const clean = name.trim().replaceAll('\\', '/').replace(/^\/+|\/+$/g, '');
    if (folder === null || clean === '') return 'It needs a name.';
    if (clean.split('/').some((part) => part === '..' || part === '.' || part.trim() === '' || /[<>:"|?*]/.test(part))) return 'That cannot be the name of a file.';
    const path = kind === 'workflow' ? `${clean.replace(/\.ovflow\.json$/, '')}.ovflow.json` : clean;
    await this.load();
    if (this.all.some((entry) => entry.path.toLowerCase() === path.toLowerCase() || entry.path.toLowerCase().startsWith(`${path.toLowerCase()}/`))) return `${path} is there already.`;
    const bench = this.#bench;
    if (kind === 'workflow') {
      await bench.newDocument();
      await bench.active.saveTo(join(folder, path));
      const error = bench.active.error;
      if (error) return error.message;
    } else {
      bench.learn.exit();
      bench.studio.leave();
      await bench.data.enter();
      if (!(await bench.data.createIn(join(folder, path), clean.split('/').pop()!))) {
        const message = bench.data.error?.message ?? 'The dataset could not be created.';
        bench.data.leave();
        return message;
      }
    }
    await this.load();
    if (kind === 'workflow') this.sought = { path };
    return null;
  }

  async showUsers(path: string): Promise<void> {
    if (this.usage?.path === path) {
      this.usage = null;
      return;
    }
    const folder = this.folder;
    if (folder === null) return;
    try {
      this.usage = { path, usage: await this.#bench.backend.workbench({ op: 'usage', folder, path }) };
    } catch (error) {
      this.error = toBackendError(error).message;
    }
  }

  /** Begins to rename a file. */
  async rename(path: string): Promise<void> {
    this.renaming = { path, to: path, plan: null };
    if (this.usage?.path !== path) await this.showUsers(path);
  }

  /** Asks what the name typed would change; the last question counts. */
  async planRename(): Promise<void> {
    const [folder, now] = [this.folder, this.renaming];
    if (folder === null || now === null) return;
    const asked = ++this.#asked;
    const to = now.to.trim();
    if (to === now.path) {
      now.plan = null;
      return;
    }
    try {
      const plan = await this.#bench.backend.workbench({ op: 'project_rename', folder, path: now.path, to, preview: true });
      if (asked === this.#asked && this.renaming) this.renaming.plan = plan;
    } catch (error) {
      this.error = toBackendError(error).message;
    }
  }

  /** Open documents whose file would change, with changes that are not saved. */
  readonly unsaved: string[] = $derived.by(() => {
    const plan = this.renaming?.plan;
    if (!plan) return [];
    const files = new Set([plan.path, ...plan.changes.map((change) => change.path)]);
    return this.#bench.documents.flatMap((model) => {
      const path = this.inside(model.doc?.path ?? null);
      return path !== null && files.has(path) && (model.doc?.dirty || model.doc?.layout_dirty) ? [path] : [];
    });
  });

  /** Renames it and shows every open document as its file is then. */
  async finishRename(): Promise<boolean> {
    const [folder, now] = [this.folder, this.renaming];
    if (folder === null || now === null) return false;
    await this.planRename();
    if (!now.plan || now.plan.refused.length > 0 || this.unsaved.length > 0) return false;
    try {
      const done = await this.#bench.backend.workbench({ op: 'project_rename', folder, path: now.path, to: now.plan.to });
      if (!done.done) {
        now.plan = done;
        return false;
      }
      this.renaming = null;
      this.usage = null;
      const changed = new Set(done.changes.map((change) => change.path));
      for (const model of this.#bench.documents) {
        const path = this.inside(model.doc?.path ?? null);
        if (path === done.path) await model.open(join(folder, done.to));
        else if (path !== null && changed.has(path)) await model.reloadFromDisk();
      }
      await this.load();
      this.sought = { path: done.to };
      return true;
    } catch (error) {
      this.error = toBackendError(error).message;
      return false;
    }
  }

  /** The path of an open document inside the folder, as the index writes it. */
  inside(file: string | null): string | null {
    return this.folder === null ? null : insideOf(this.folder, file);
  }

  /** The files a node reads, as the saved workflow says. */
  filesOf(file: string | null, subgraph: string | null, node: string): Reference[] {
    const here = this.inside(file);
    const from = subgraph === null ? node : `${subgraph}/${node}`;
    return here === null ? [] : (this.all.find((entry) => entry.path === here)?.references.filter((reference) => reference.from === from) ?? []);
  }

  /** Shows a file of the folder among the others: no search, its folders open. */
  async reveal(path: string): Promise<void> {
    this.#bench.shell.show('project');
    const searched = this.query !== '' || this.category !== null || this.problems;
    this.query = '';
    this.category = null;
    this.problems = false;
    const parts = path.split('/');
    for (let i = 1; i < parts.length; i++) this.memory.set(`fold:${parts.slice(0, i).join('/')}`, true);
    if (searched || this.entries === null) await this.load();
    this.sought = { path };
  }

  /** With the workflow it began from, if that is still there. */
  async #openExperiment(file: string): Promise<void> {
    const bench = this.#bench;
    try {
      const { workflow } = await bench.backend.workbench({ op: 'experiment', experiment: file });
      if (workflow !== null) await bench.open(workflow);
    } catch (error) {
      this.error = toBackendError(error).message;
      return;
    }
    await bench.active.experiment.open(file);
  }

  /** Opens an entry where it is worked on. */
  async open(entry: ProjectEntry): Promise<void> {
    const folder = this.folder;
    if (folder === null) return;
    const file = join(folder, entry.path);
    const bench = this.#bench;
    if (entry.category === 'workflow') await bench.open(file);
    else if (entry.format === 'openvision.experiment') await this.#openExperiment(file);
    else if (entry.category === 'dataset' && entry.format !== undefined) {
      bench.learn.exit();
      bench.studio.leave();
      await bench.data.enter();
      await bench.data.openAt(file);
    } else if (entry.category === 'resource') {
      bench.active.bottomTab = 'resources';
      await bench.active.resources.inspect(file);
    } else await this.showUsers(entry.path);
  }
}
