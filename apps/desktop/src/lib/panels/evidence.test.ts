// What a run left behind: a profile, a recording, work in the background.
import { tick } from 'svelte';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Answers } from '$lib/bindings/workbench/Answers';
import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { formatBytes } from '$lib/format';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import known from '../../test/fixtures/workbench-answers.json';
import ProfileSummary from './ProfileSummary.svelte';
import Recordings from './Recordings.svelte';
import Tasks from './Tasks.svelte';

beforeAll(registerBuiltins);
let backend: FakeBackend;
let model: AppModel;

beforeEach(async () => {
  backend = new FakeBackend();
  backend.files = { ...backend.files, ...(structuredClone(known) as unknown as Partial<Answers>) };
  model = new AppModel(backend);
  await model.init();
});
const text = (id: string) => screen.getByTestId(id).textContent?.replace(/\s+/g, ' ').trim() ?? '';

describe('a profile', () => {
  it('names the nodes with the most work and says what the numbers are of', async () => {
    render(ProfileSummary, { model });
    expect(screen.queryByTestId('profile')).toBeNull();
    await fireEvent.click(screen.getByTestId('profile-measure'));
    await waitFor(() => expect(text('profile-work-threshold')).toContain('60 %'));
    expect(text('profile-work-threshold')).toContain('Extends the run');
    expect(text('profile-work-count')).toContain('Slows concurrent nodes');
    // A test is not built for speed, and that is said beside every number.
    expect(document.body.textContent).toContain('Not an optimized build');
    expect(text('profile-memory')).toContain('images');
    await fireEvent.click(screen.getByTestId('profile-work-threshold'));
    expect(model.selection).toEqual(['threshold']);
  });

  it('says when the workflow has changed since', async () => {
    render(ProfileSummary, { model });
    await fireEvent.click(screen.getByTestId('profile-measure'));
    await waitFor(() => expect(screen.getByTestId('profile')).toBeTruthy());
    expect(document.body.textContent).not.toContain('earlier revision');
    await model.edit([{ op: 'rename_workflow', name: 'x' } as never]);
    await waitFor(() => expect(document.body.textContent).toContain('earlier revision'));
  });
});

describe('a recording', () => {
  it('begins with what failed, and shows what there was then', async () => {
    backend.folderPath = 'C:/runs/one';
    render(Recordings, { model });
    await fireEvent.click(screen.getByTestId('open-recording'));
    await waitFor(() => expect(screen.getByTestId('recording')).toBeTruthy());
    const failed = backend.files.events!.events;
    await waitFor(() => expect(screen.getByTestId(`event-${failed[0]!.path}`)).toBeTruthy());
    expect(failed.every((e) => e.status === 'failed')).toBe(true);
    expect(backend.callsTo('workbench')).toContainEqual([{ op: 'events', recording: 'C:/runs/one', query: { limit: 100, status: 'failed' } }]);
    await fireEvent.click(screen.getByTestId(`event-${failed[0]!.path}`));
    await waitFor(() => expect(screen.getByTestId('moment')).toBeTruthy());
    // Looking runs nothing.
    expect(backend.callsTo('runWorkflow')).toEqual([]);
  });

  it('is made where the person says, and opened', async () => {
    backend.data.target = 'C:/runs/two';
    render(Recordings, { model });
    await fireEvent.click(screen.getByTestId('record-run'));
    await waitFor(() => expect(backend.callsTo('recordWorkflow')).toEqual([['C:/runs/two']]));
    await waitFor(() => expect(screen.getByTestId('recording')).toBeTruthy());
  });
});

describe('work in the background', () => {
  const task = (over: Partial<TaskRecord>): TaskRecord =>
    ({
      id: 'k0001',
      kind: 'optimization.run',
      title: 'Search o0001',
      by: { name: 'Ada' },
      status: 'running',
      program: { name: 'ov', process: 2 },
      created: 2,
      seconds: 3,
      progress: { done: 4, of: 16 },
      ...over,
    }) as unknown as TaskRecord;

  it('takes no place while there is none', () => {
    render(Tasks, { model });
    expect(screen.queryByTestId('tasks-open')).toBeNull();
  });

  it('is shown whichever program does it, and can be stopped', async () => {
    await model.data.openAt('C:/sets/plates');
    backend.files.tasks = { tasks: [task({}), task({ id: 'k0000', status: 'completed' })], active: 1, waiting: 0 } as unknown as Answers['tasks'];
    backend.files.task_cancel = task({ status: 'cancelling' });
    render(Tasks, { model });
    await waitFor(() => expect(text('tasks-open')).toBe('Search o0001, 4 of 16'));
    await fireEvent.click(screen.getByTestId('tasks-open'));
    await waitFor(() => expect(text('task-k0001')).toContain('4 of 16'));
    expect(screen.queryByTestId('task-stop-k0000')).toBeNull();
    await fireEvent.click(screen.getByTestId('task-stop-k0001'));
    await waitFor(() => expect(backend.callsTo('workbench')).toContainEqual([{ op: 'task_cancel', folder: 'C:/sets/plates', task: 'k0001' }]));
  });

  it('says what ended while nobody looked, and leads to what it made when asked', async () => {
    await model.data.openAt('C:/sets/plates');
    backend.windowWork = [task({ id: 'k0007', kind: 'workflow.record', title: 'Recording of part', result: { recording: 'C:/runs/a' } })];
    backend.files.tasks = { tasks: [], active: 0, waiting: 0 };
    await model.tasks.load();
    backend.windowWork = [task({ id: 'k0007', status: 'completed', title: 'Recording of part', result: { recording: 'C:/runs/a' } })];
    await model.tasks.load();
    render(Tasks, { model });
    expect(text('tasks-open')).toContain('Recording of part: completed');
    expect(model.bottomTab).not.toBe('debug');
    await fireEvent.click(screen.getByTestId('tasks-open'));
    expect(model.tasks.news).toEqual([]);
    await waitFor(() => expect(screen.queryByTestId('task-go-k0007')).not.toBeNull());
    await fireEvent.click(screen.getByTestId('task-go-k0007'));
    await waitFor(() => expect(model.recordingWanted).toBe('C:/runs/a'));
    expect([model.bottomTab, model.tasks.open]).toEqual(['debug', false]);
  });

  it('opened, lists what is true now: a task begun and stopped since the last look too', async () => {
    backend.windowWork = [];
    await model.tasks.load();
    render(Tasks, { model });
    backend.windowWork = [task({ id: 'k0009', status: 'cancelled', title: 'Where the time of heavy goes' })];
    model.tasks.show();
    await waitFor(() => expect(screen.getByTestId('task-k0009').dataset.status).toBe('cancelled'));
  });

  it('opened, never shows first what the last look found: a stopped task is not seen stopping', async () => {
    backend.windowWork = [task({ id: 'k0010', status: 'cancelling' })];
    await model.tasks.load();
    render(Tasks, { model });
    backend.windowWork = [task({ id: 'k0010', status: 'cancelled' })];
    await model.tasks.show();
    await tick();
    expect(screen.getByTestId('task-k0010').dataset.status).toBe('cancelled');
  });

  it('keeps the newer of two looks that cross: one asked while the task stopped and answered late is not shown', async () => {
    render(Tasks, { model });
    let answer!: (tasks: TaskRecord[]) => void;
    vi.spyOn(model.backend, 'windowTasks').mockReturnValueOnce(new Promise((done) => (answer = done)));
    const early = model.tasks.load();
    backend.windowWork = [task({ id: 'k0012', status: 'cancelled' })];
    await model.tasks.show();
    await waitFor(() => expect(screen.getByTestId('task-k0012').dataset.status).toBe('cancelled'));
    answer([task({ id: 'k0012', status: 'cancelling' })]);
    await early;
    await tick();
    expect(screen.getByTestId('task-k0012').dataset.status).toBe('cancelled');
    expect(model.tasks.all.map((t) => t.task.status)).toEqual(['cancelled']);
  });

  it('follows a task through each state it is in, and offers Stop only while stopping can be asked', async () => {
    render(Tasks, { model });
    const row = () => screen.getByTestId('task-k0011');
    const shows = async (status: string, stop: boolean) => {
      await model.tasks.load();
      await waitFor(() => expect(row().dataset.status).toBe(status));
      expect(screen.queryByTestId('task-stop-k0011') !== null).toBe(stop);
    };
    backend.windowWork = [task({ id: 'k0011', status: 'running' })];
    model.tasks.show();
    await shows('running', true);
    backend.windowWork = [task({ id: 'k0011', status: 'cancelling' })];
    await shows('cancelling', false);
    backend.windowWork = [task({ id: 'k0011', status: 'cancelled' })];
    await shows('cancelled', false);
    // Others end as they end.
    for (const status of ['completed', 'failed'] as const) {
      backend.windowWork = [task({ id: 'k0011', status: 'running' })];
      await shows('running', true);
      backend.windowWork = [task({ id: 'k0011', status, ...(status === 'failed' ? { failure: { code: 'no-samples', message: 'there are none' } } : {}) })];
      await shows(status, false);
    }
    expect(row().textContent).toContain('there are none');
  });

  it('goes to the search of the dataset a task belongs to, also from elsewhere', async () => {
    await model.data.openAt('C:/sets/plates');
    model.data.leave();
    const search = vi.spyOn(model.data.optimize, 'open').mockResolvedValue();
    await model.tasks.go({ key: 'x', folder: 'C:/sets/plates', task: task({ status: 'interrupted', result: { optimization: 'o0001' } }) });
    expect([model.data.open, model.data.tab, model.data.evaluate.part]).toEqual([true, 'evaluate', 'search']);
    expect(search).toHaveBeenCalledWith('o0001');
  });
});

it('writes sizes in three digits', () => {
  expect([0, 999, 1000, 12_600_000, 314_000_000].map(formatBytes)).toEqual(['0 B', '999 B', '1 kB', '12.6 MB', '314 MB']);
});
