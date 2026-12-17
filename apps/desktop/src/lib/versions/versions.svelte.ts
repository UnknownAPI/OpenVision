// Version control of the folder one works in. Git is asked, and files are
// compared by what they mean, by the service (`ov_workbench`, docs/
// version-control.md). Nothing is staged, committed or written without a
// person pressing for it.
import type { Branch } from '$lib/bindings/workbench/Branch';
import type { ChangedFile } from '$lib/bindings/workbench/ChangedFile';
import type { Commit } from '$lib/bindings/workbench/Commit';
import type { CommitFile } from '$lib/bindings/workbench/CommitFile';
import type { ConflictView } from '$lib/bindings/workbench/ConflictView';
import type { GitStatus } from '$lib/bindings/workbench/GitStatus';
import type { VersionComparison } from '$lib/bindings/workbench/VersionComparison';
import type { VersionControl } from '$lib/bindings/workbench/VersionControl';
import type { Whose } from '$lib/bindings/Whose';
import { toBackendError } from '$lib/backend/api';
import { join } from '$lib/shell/project.svelte';
import type { Workbench } from '$lib/shell/workbench.svelte';

const PAGE = 30;

/** A file in two states, looked at. */
export interface Looked {
  key: string;
  path: string;
  was: string | null;
  from: string;
  to: string;
  answer: VersionComparison | null;
}

export class VersionsModel {
  readonly #bench: Workbench;
  status = $state.raw<GitStatus | null>(null);
  /** Why there is none: the code and the words. */
  without = $state.raw<[string, string] | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  looked = $state.raw<Looked | null>(null);
  subject = $state('');
  body = $state('');
  /** The person has written; a proposal does not take its place. */
  written = $state(false);
  committing = $state(false);
  commits = $state.raw<Commit[] | null>(null);
  more = $state(false);
  /** Only commits of this file. */
  of = $state<string | null>(null);
  /** The history is open. */
  past = $state(false);
  commit = $state.raw<{ id: string; files: CommitFile[] | null } | null>(null);
  branches = $state.raw<Branch[] | null>(null);
  conflict = $state.raw<{ path: string; view: ConflictView } | null>(null);
  decided = $state<Record<string, Whose>>({});
  #folder: string | null = null;
  #asked = 0;
  #looks = 0;

  constructor(bench: Workbench) {
    this.#bench = bench;
  }

  readonly staged: ChangedFile[] = $derived(this.status?.files.filter((f) => f.staged) ?? []);
  readonly changed: ChangedFile[] = $derived(this.status?.files.filter((f) => !f.conflicted && (f.unstaged || f.untracked)) ?? []);
  readonly conflicted: ChangedFile[] = $derived(this.status?.files.filter((f) => f.conflicted) ?? []);
  /** Every file that is not as committed, by its path in the folder. */
  readonly byPath: Map<string, ChangedFile> = $derived(new Map(this.status?.files.map((f) => [f.path, f]) ?? []));
  /** Open files with changes git cannot see, because they are not saved. */
  readonly unsaved: string[] = $derived.by(() => {
    const { project, documents } = this.#bench;
    return documents.flatMap((m) => (m.doc?.dirty || m.doc?.layout_dirty ? (project.inside(m.doc.path) ?? []) : []));
  });

  #take(answer: VersionControl): void {
    this.status = answer.status ?? null;
    this.without = answer.without ?? null;
  }
  async #do(what: (folder: string) => Promise<void>): Promise<boolean> {
    const { folder } = this.#bench.project;
    if (folder === null) return false;
    try {
      await what(folder);
      this.error = null;
      return true;
    } catch (e) {
      this.error = toBackendError(e).message;
      return false;
    }
  }

  /** Asks git again. */
  async load(): Promise<void> {
    const { folder } = this.#bench.project;
    if (folder !== this.#folder) this.#forget(folder);
    if (folder === null) return;
    const mine = ++this.#asked;
    this.loading = true;
    await this.#do(async () => {
      const answer = await this.#bench.backend.workbench({ op: 'git_status', folder });
      if (mine !== this.#asked) return;
      const before = this.status;
      this.#take(answer);
      if (before?.index !== this.status?.index) await this.#propose();
      if (before && before.head !== this.status?.head && this.commits) await this.history();
      if (this.looked && before) void this.#look(this.looked);
    });
    if (mine === this.#asked) this.loading = false;
  }
  /** After something that may have changed files, when somebody looked before. */
  again(): void {
    if (this.#folder !== null && this.#folder === this.#bench.project.folder && this.status) void this.load();
  }
  #forget(folder: string | null): void {
    this.#folder = folder;
    this.status = this.without = this.looked = this.commits = this.commit = this.branches = this.conflict = null;
    this.error = this.of = null;
    [this.subject, this.body, this.written] = ['', '', false];
  }

  async #propose(): Promise<void> {
    if (this.written) return;
    if (this.staged.length === 0) {
      [this.subject, this.body] = ['', ''];
      return;
    }
    await this.#do(async (folder) => {
      const proposal = await this.#bench.backend.workbench({ op: 'git_propose', folder });
      if (!this.written) [this.subject, this.body] = [proposal.subject, proposal.body];
    });
  }
  /** The proposal again, instead of what was written. */
  async propose(): Promise<void> {
    this.written = false;
    await this.#propose();
  }

  async stage(files: ChangedFile[], on: boolean): Promise<void> {
    // With a rename both names change.
    const paths = files.flatMap((f) => (f.from && !on ? [f.path, f.from] : [f.path]));
    await this.#do(async (folder) => {
      this.#take(await this.#bench.backend.workbench({ op: on ? 'git_stage' : 'git_unstage', folder, paths }));
      await this.#propose();
      if (this.looked && paths.includes(this.looked.path)) this.looked = null;
    });
  }

  async commitStaged(): Promise<void> {
    const { status } = this;
    if (!status || this.committing) return;
    this.committing = true;
    const message = this.body.trim() ? `${this.subject.trim()}\n\n${this.body.trim()}\n` : `${this.subject.trim()}\n`;
    const done = await this.#do(async (folder) => {
      await this.#bench.backend.workbench({ op: 'git_commit', folder, message, index: status.index });
    });
    this.committing = false;
    if (!done) {
      // What the hook or git said stays, beside what is true now.
      const { error } = this;
      await this.load();
      this.error = error;
      return;
    }
    [this.subject, this.body, this.written] = ['', '', false];
    await this.load();
  }

  // ---- Looking at a difference ----------------------------------------------

  look(path: string, from: string, to: string, was: string | null = null): void {
    const key = `${path} ${from} ${to}`;
    if (this.looked?.key === key) {
      this.looked = null;
      return;
    }
    this.looked = { key, path, was, from, to, answer: null };
    void this.#look(this.looked);
  }
  async #look(looked: Looked): Promise<void> {
    const mine = ++this.#looks;
    await this.#do(async (folder) => {
      const { path, was, from, to } = looked;
      const answer = await this.#bench.backend.workbench({ op: 'git_compare', folder, path, from, to, ...(was ? { was } : {}) });
      if (mine === this.#looks && this.looked?.key === looked.key) this.looked = { ...looked, answer };
    });
  }

  /**
   * Opens the workflow as it is, beside what it was: the graph marks what
   * differs, and each difference can be made as it was.
   */
  async compareInGraph(path: string, version: string, called: string, was: string | null = null): Promise<void> {
    await this.#do(async (folder) => {
      const file = await this.#bench.backend.workbench({ op: 'git_version', folder, path: was ?? path, version });
      const model = await this.#bench.open(join(folder, path));
      if (!model) return;
      model.compareTo(file, called);
      this.#bench.shell.show('workflow');
    });
  }

  // ---- History --------------------------------------------------------------

  async history(of: string | null = this.of, further = false): Promise<void> {
    if (of !== this.of) this.commits = this.commit = null;
    this.of = of;
    await this.#do(async (folder) => {
      const before = further ? (this.commits ?? []) : [];
      const page = await this.#bench.backend.workbench({ op: 'git_history', folder, offset: before.length, limit: PAGE, ...(of ? { path: of } : {}) });
      if (of !== this.of) return;
      this.commits = [...before, ...page.commits];
      this.more = page.more;
    });
  }
  async open(id: string): Promise<void> {
    if (this.commit?.id === id) {
      this.commit = null;
      return;
    }
    this.commit = { id, files: null };
    await this.#do(async (folder) => {
      const files = await this.#bench.backend.workbench({ op: 'git_files', folder, commit: id });
      if (this.commit?.id === id) this.commit = { id, files };
    });
  }
  async loadBranches(): Promise<void> {
    await this.#do(async (folder) => {
      this.branches = await this.#bench.backend.workbench({ op: 'git_branches', folder });
    });
  }
  /** Shows the earlier versions of a workflow of the folder. */
  async historyOf(file: string | null): Promise<void> {
    const path = this.#bench.project.inside(file);
    this.#bench.shell.show('versions');
    await this.load();
    if (path === null || !this.status) return;
    this.past = true;
    await this.history(path);
  }

  // ---- Conflicts ------------------------------------------------------------

  async review(path: string): Promise<void> {
    await this.#do(async (folder) => {
      const view = await this.#bench.backend.workbench({ op: 'git_conflict', folder, path });
      this.decided = {};
      this.conflict = { path, view };
    });
  }
  /** Writes the workflow as decided and shows it. It is not staged by that. */
  async resolve(): Promise<void> {
    const { conflict } = this;
    if (!conflict) return;
    await this.#do(async (folder) => {
      await this.#bench.backend.workbench({ op: 'git_resolve', folder, path: conflict.path, decided: { ...this.decided } });
      this.conflict = null;
      await this.load();
      await this.#bench.open(join(folder, conflict.path));
    });
  }
}
