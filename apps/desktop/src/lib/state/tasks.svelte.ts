// What works in the background (docs/tasks.md): the tasks of the open
// dataset, whichever program runs them. Asked for now and then, more often
// while something runs.

import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
import type { TaskStatus } from '$lib/bindings/tasks/TaskStatus';
import type { AppModel } from './app.svelte';

const BUSY_MS = 1000;
const IDLE_MS = 5000;
const OVER: ReadonlySet<TaskStatus> = new Set<TaskStatus>(['cancelled', 'completed', 'failed', 'interrupted']);
export const isOver = (task: TaskRecord): boolean => OVER.has(task.status);

export class TasksModel {
  readonly #at: () => AppModel;
  /** The document one works on. */
  get #app(): AppModel {
    return this.#at();
  }
  tasks = $state.raw<TaskRecord[]>([]);
  readonly active = $derived(this.tasks.filter((t) => !isOver(t)));

  #timer: ReturnType<typeof setTimeout> | null = null;
  #following = false;

  constructor(at: () => AppModel) {
    this.#at = at;
  }

  get folder(): string | null {
    return this.#app.data.path;
  }

  /** Follows the tasks until the returned function is called. */
  follow(): () => void {
    this.#following = true;
    void this.#again();
    return () => {
      this.#following = false;
      if (this.#timer !== null) clearTimeout(this.#timer);
      this.#timer = null;
    };
  }
  async #again(): Promise<void> {
    await this.load();
    if (!this.#following) return;
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = setTimeout(() => void this.#again(), this.active.length > 0 ? BUSY_MS : IDLE_MS);
  }

  async load(): Promise<void> {
    const folder = this.folder;
    if (folder === null) {
      this.tasks = [];
      return;
    }
    try {
      const list = await this.#app.backend.workbench({ op: 'tasks', folder });
      // The same list again is no change: nothing is drawn anew.
      if (this.folder === folder && JSON.stringify(list.tasks) !== JSON.stringify(this.tasks)) this.tasks = list.tasks;
    } catch {
      // Asked again soon; nobody waits for this.
    }
  }

  /** Asks a task to stop, in whichever program it runs. */
  async stop(task: string): Promise<void> {
    const folder = this.folder;
    if (folder === null) return;
    await this.#app.attempt(async () => {
      await this.#app.backend.workbench({ op: 'task_cancel', folder, task });
    });
    await this.load();
  }
}
