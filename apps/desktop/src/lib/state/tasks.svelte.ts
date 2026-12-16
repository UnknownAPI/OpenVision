// What works in the background (docs/tasks.md): what this window does, and
// the tasks of every dataset that was open in it, whichever program runs
// them. The services keep them; this asks now and then, more often while
// something runs.

import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
import type { TaskStatus } from '$lib/bindings/tasks/TaskStatus';
import { taskResults, type TaskResult } from '$lib/extensibility/registry';
import type { AppModel } from './app.svelte';

const BUSY_MS = 1000;
const IDLE_MS = 5000;
const OVER: ReadonlySet<TaskStatus> = new Set<TaskStatus>(['cancelled', 'completed', 'failed', 'interrupted']);
export const isOver = (task: TaskRecord): boolean => OVER.has(task.status);

/** A task and where it is kept; `null`: in this window, for as long as it is open. */
export interface KnownTask {
  key: string;
  folder: string | null;
  task: TaskRecord;
}

export class TasksModel {
  readonly #at: () => AppModel;
  /** The document one works on. */
  get #app(): AppModel {
    return this.#at();
  }
  /** The newest first. */
  all = $state.raw<KnownTask[]>([]);
  readonly active = $derived(this.all.filter((t) => !isOver(t.task)));
  /** Ended while nobody looked: what the sign in the bar is about. */
  news = $state.raw<string[]>([]);
  open = $state(false);

  readonly #folders = new Set<string>();
  #running = new Set<string>();
  #timer: ReturnType<typeof setTimeout> | null = null;
  /** Looks asked and the newest one shown: an answer overtaken by a newer one is old. */
  #asked = 0;
  #shown = 0;
  /** The bar and the bar of a studio follow in turn. */
  #followers = 0;

  constructor(at: () => AppModel) {
    this.#at = at;
  }

  /** Follows the tasks until the returned function is called. */
  follow(): () => void {
    this.#followers += 1;
    if (this.#followers === 1) void this.#again();
    return () => {
      this.#followers -= 1;
      if (this.#followers > 0) return;
      if (this.#timer !== null) clearTimeout(this.#timer);
      this.#timer = null;
    };
  }
  async #again(): Promise<void> {
    await this.load();
    if (this.#followers === 0) return;
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#again(), this.active.length > 0 ? BUSY_MS : IDLE_MS);
  }

  async load(): Promise<void> {
    const turn = ++this.#asked;
    const { backend, data } = this.#app;
    if (data.path !== null) this.#folders.add(data.path);
    const of = async (folder: string | null): Promise<KnownTask[]> => {
      try {
        const list = folder === null ? await backend.windowTasks() : (await backend.workbench({ op: 'tasks', folder })).tasks;
        return list.map((task) => ({ key: `${folder ?? ''}#${task.id}`, folder, task }));
      } catch {
        // Asked again soon; what was known stays until then.
        return this.all.filter((t) => t.folder === folder);
      }
    };
    const found = (await Promise.all([null, ...this.#folders].map(of))).flat();
    // A look asked earlier that answers later says what was, not what is.
    if (turn < this.#shown) return;
    this.#shown = turn;
    const began = ({ task }: KnownTask) => task.started ?? task.created;
    found.sort((a, b) => (began(a) < began(b) ? 1 : began(a) > began(b) ? -1 : 0));
    const now = new Set(found.filter((t) => !isOver(t.task)).map((t) => t.key));
    const ended = found.filter((t) => this.#running.has(t.key) && !now.has(t.key) && t.task.status !== 'cancelled').map((t) => t.key);
    this.#running = now;
    if (ended.length > 0 && !this.open) this.news = [...this.news, ...ended];
    // The same list again is no change: nothing is drawn anew.
    if (JSON.stringify(found) !== JSON.stringify(this.all)) this.all = found;
  }

  async show(on = true): Promise<void> {
    if (!on) {
      this.open = false;
      return;
    }
    this.news = [];
    // What is shown is what is true now, not what the last look found: a task
    // begun and stopped between two looks is listed too, and one that ended
    // is not shown as it was a moment before.
    await this.load();
    this.open = true;
  }

  /** Asks a task to stop, in whichever program it runs. */
  async stop({ folder, task }: KnownTask): Promise<void> {
    await this.#app.attempt(async () => {
      if (folder === null) await this.#app.backend.cancelWindowTask(task.id);
      else await this.#app.backend.workbench({ op: 'task_cancel', folder, task: task.id });
    });
    await this.load();
  }

  /** Where what it made, or what there is to go on from, is looked at. */
  leads({ task }: KnownTask): { to: TaskResult; value: string } | null {
    const made = task.result;
    if (made === null || typeof made !== 'object') return null;
    for (const [key, value] of Object.entries(made)) {
      const to = taskResults.get(key);
      if (to && (to.partial || task.status === 'completed')) return { to, value: String(value) };
    }
    return null;
  }
  /** A person goes there; nothing that ends does it by itself. */
  async go(known: KnownTask): Promise<void> {
    const found = this.leads(known);
    if (!found) return;
    this.open = false;
    await found.to.open(this.#app.bench, found.value, known);
  }
}
