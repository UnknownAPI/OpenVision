// Long work of the window that is begun where it is shown (a profile, a
// recording) and stopped there too: the same task the Task Center lists and
// stops (docs/tasks.md), with the same end, `cancelled`.
import { toBackendError } from '$lib/backend/api';
import type { AppModel } from './app.svelte';
import { isOver } from './tasks.svelte';

/** How long a Stop pressed at once waits for the work to be listed. */
const LISTED_MS = 2000;

/** Asks the work of `kind` for this document that has not ended to stop. False when there is none. */
export async function stopWork(model: AppModel, kind: string): Promise<boolean> {
  const subject = model.doc?.path ?? null;
  const until = Date.now() + LISTED_MS;
  for (;;) {
    const all = await model.backend.windowTasks();
    const going = all.filter((t) => t.kind === kind && !isOver(t) && t.status !== 'cancelling');
    // The one of this document; a subject written another way still names the only one.
    const own = going.filter((t) => (t.subject ?? null) === subject);
    const running = own.length > 0 || going.length > 1 ? own : going;
    for (const task of running) await model.backend.cancelWindowTask(task.id);
    // Pressed the moment it began, it may not be listed yet.
    if (running.length > 0 || Date.now() > until) return running.length > 0;
    await new Promise((resolve) => setTimeout(resolve, 100));
  }
}

/** The work failed because a person stopped it: that is said as stopped, not as an error. */
export function wasStopped(error: unknown): boolean {
  return toBackendError(error).kind === 'cancelled';
}
