// Where the results of tasks are looked at (`taskResults`), by the key their
// reference has. A contribution registers its own the same way.
import { taskResults } from '$lib/extensibility/registry';
import type { DataTab } from '$lib/state/data.svelte';
import type { KnownTask } from '$lib/state/tasks.svelte';
import type { Workbench } from './workbench.svelte';

/** The dataset a task belongs to, in its studio. */
async function dataset(bench: Workbench, { folder, task }: KnownTask, tab: DataTab): Promise<boolean> {
  const at = folder ?? task.subject;
  if (!at) return false;
  bench.learn.exit();
  bench.studio.leave();
  await bench.data.enter();
  if (bench.data.path !== at && !(await bench.data.openAt(at))) return false;
  bench.data.go(tab);
  return true;
}
/** The workflow a task was about, with the panel below. */
async function workflow(bench: Workbench, { task }: KnownTask, tab: string): Promise<void> {
  bench.learn.exit();
  bench.studio.leave();
  bench.data.leave();
  if (task.subject) await bench.open(task.subject);
  bench.active.bottomTab = tab;
  bench.shell.lower = true;
}

taskResults.register('study', {
  name: 'Open the study',
  partial: true,
  open: async (bench, study, task) => {
    if (!(await dataset(bench, task, 'evaluate'))) return;
    bench.data.evaluate.part = 'study';
    await bench.data.evaluate.open(study);
  },
});
taskResults.register('optimization', {
  name: 'Open optimization',
  partial: true,
  open: async (bench, id, task) => {
    if (!(await dataset(bench, task, 'evaluate'))) return;
    bench.data.evaluate.part = 'search';
    await bench.data.optimize.open(id);
  },
});
taskResults.register('experiment', { name: 'Open the training', partial: true, open: async (bench, id, task) => void ((await dataset(bench, task, 'train')) && (await bench.data.train.open(id))) });
taskResults.register('model', { name: 'Open the model', partial: true, open: async (bench, id, task) => void ((await dataset(bench, task, 'train')) && (await bench.data.train.show(id))) });
taskResults.register('timings', { name: 'Show the timings', open: (bench, _, task) => workflow(bench, task, 'timings') });
taskResults.register('batch', { name: 'Show the samples', partial: true, open: (bench, _, task) => workflow(bench, task, 'dataset') });
taskResults.register('recording', {
  name: 'Open recording',
  open: async (bench, folder, task) => {
    await workflow(bench, task, 'debug');
    bench.active.recordingWanted = folder;
  },
});
taskResults.register('calibration', {
  name: 'Open the calibration',
  partial: true,
  open: (bench) => {
    bench.learn.exit();
    bench.data.leave();
    return bench.studio.enter();
  },
});
