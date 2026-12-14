// The folder one works in. Its files come from the project index of the
// service (docs/projects.md), which `ov project` and agents ask too: nothing is
// listed, sorted into kinds or checked here.
import type { Category } from '$lib/bindings/Category';
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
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
  #ticket = 0;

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

  /** Opens an entry where it is worked on. */
  async open(entry: ProjectEntry): Promise<void> {
    const folder = this.folder;
    if (folder === null) return;
    const file = join(folder, entry.path);
    const bench = this.#bench;
    if (entry.category === 'workflow') await bench.open(file);
    else if (entry.category === 'dataset' && entry.format !== undefined) {
      bench.studio.leave();
      await bench.data.enter();
      await bench.data.openAt(file);
    } else if (entry.category === 'resource') {
      bench.active.bottomTab = 'resources';
      await bench.active.resources.inspect(file);
    } else await this.showUsers(entry.path);
  }
}
