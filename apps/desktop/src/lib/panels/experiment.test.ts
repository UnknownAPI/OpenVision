// What is not saved is set aside, run on both sides and taken over. The
// answers are those of the real service.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import answers from '../../test/fixtures/workbench-answers.json';
import { Workbench } from '$lib/shell/workbench.svelte';
import BottomPanel from './BottomPanel.svelte';

async function ready() {
  const backend = new FakeBackend();
  backend.files = { ...backend.files, ...(answers as object), experiment_run: { run: answers.experiment.runs[0], recording: null } as never };
  backend.doc = { ...fixtures.document(), path: 'C:/sets/part.ovflow.json', dirty: true };
  backend.onDisk = fixtures.document();
  backend.pickResourceSavePath = () => Promise.resolve('C:/sets/stricter.ovexp.json');
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}
const asked = (backend: FakeBackend) => backend.callsTo('workbench').map(([request]) => request as { op: string });

describe('an experiment', () => {
  it('takes what is not saved, and only then goes the document back', async () => {
    const { model, backend } = await ready();
    const done = await model.experiment.setAside();
    expect(model.error).toBeNull();
    expect(done).toBe(true);
    const order = backend.calls.map(([name]) => name).filter((name) => name === 'setAside' || name === 'reloadDocument');
    expect(order).toEqual(['setAside', 'reloadDocument']);
    expect(backend.callsTo('setAside')).toEqual([['stricter', 'C:/sets/stricter.ovexp.json']]);
    expect(model.bottomTab).toBe('experiment');
  });

  it('keeps the document when it could not be written', async () => {
    const { model, backend } = await ready();
    backend.setAside = () => Promise.reject({ kind: 'file_exists', message: 'exists already', diagnostics: [] });
    expect(await model.experiment.setAside()).toBe(false);
    expect(backend.callsTo('reloadDocument')).toHaveLength(0);
    expect(model.error?.message).toContain('exists');
  });

  it('runs both sides, shows first what differs and takes the chosen changes over', async () => {
    const { model, backend } = await ready();
    render(BottomPanel, { model });
    expect(screen.queryByTestId('tab-experiment')).toBeNull();
    await model.experiment.open('C:/sets/stricter.ovexp.json');
    await waitFor(() => screen.getByTestId('experiment'));
    expect([...screen.getByTestId('experiment-outputs').querySelectorAll('tbody tr')].map((row) => (row as HTMLElement).dataset.differs)).toEqual(['true', 'false', 'false']);
    expect(screen.getByTestId('experiment-change').textContent).toMatch(/compare\.b/);

    await fireEvent.click(screen.getByTestId('experiment-run'));
    await waitFor(() => expect(asked(backend).filter((r) => r.op === 'experiment_run')).toMatchObject([{ side: 'base' }, { side: 'experiment' }]));
    await fireEvent.click(screen.getByTestId('experiment-change').querySelector('input')!);
    expect(screen.getByTestId<HTMLButtonElement>('experiment-take').disabled).toBe(true);
    await fireEvent.click(screen.getByTestId('experiment-change').querySelector('input')!);
    await waitFor(() => expect(screen.getByTestId<HTMLButtonElement>('experiment-take').disabled).toBe(false));
    await fireEvent.click(screen.getByTestId('experiment-take'));
    await waitFor(() => expect(backend.callsTo('applyPatch')).toEqual([[backend.files.experiment_promotion!.patch]]));
    await fireEvent.click(screen.getByLabelText('Close the experiment'));
    expect(model.bottomTab).toBe('results');
  });
});

describe('an experiment in the window', () => {
  async function opened() {
    const backend = new FakeBackend();
    backend.files = { ...backend.files, ...(answers as object) };
    backend.doc = { ...fixtures.document(), path: 'C:/sets/part.ovflow.json' };
    const bench = new Workbench(backend);
    await bench.start();
    const model = bench.active;
    await model.experiment.open('C:/sets/stricter.ovexp.json');
    return { bench, model, backend };
  }

  it('opens its copy in a tab of its own, marked, and keeps it in the experiment file', async () => {
    const { bench, model, backend } = await opened();
    render(BottomPanel, { model });
    await fireEvent.click(screen.getByTestId('experiment-edit'));
    await waitFor(() => expect(bench.documents).toHaveLength(2));
    const copy = bench.active;
    expect(copy).not.toBe(model);
    expect(copy.experimentOf).toBe('C:/sets/stricter.ovexp.json');
    // Edited like any document, then saved: into the experiment, never as a workflow.
    await copy.edit({ op: 'set_metadata', name: 'tried', description: '' });
    expect(copy.doc?.dirty).toBe(true);
    await copy.save();
    expect(copy.doc?.dirty).toBe(false);
    expect(backend.callsTo('keepExperimentCopy')).toEqual([['C:/sets/stricter.ovexp.json']]);
    expect(backend.callsTo('saveDocument')).toEqual([]);
    // The experiment is read again where it is shown.
    expect(asked(backend).filter((r) => r.op === 'experiment').length).toBeGreaterThan(1);
    // Asked again, the tab that is there is shown.
    bench.show(model);
    await model.experiment.edit();
    expect(bench.documents).toHaveLength(2);
    expect(bench.active).toBe(copy);
  });

  it('shows the files its runs read, those that differ first', async () => {
    const { model } = await opened();
    render(BottomPanel, { model });
    await waitFor(() => screen.getByTestId('experiment-files'));
    const rows = screen.getAllByTestId('experiment-file');
    expect(rows.length).toBe(model.experiment.files.length);
    expect(rows[0]!.textContent).toContain(model.experiment.files[0]!.path);
    expect(model.experiment.files[0]!.base?.bytes).toBeGreaterThan(0);
  });

  it('lists old experiments and deletes the chosen ones after naming them', async () => {
    const { model, backend } = await opened();
    backend.files = {
      ...backend.files,
      experiments: { experiments: [{ path: 'old.ovexp.json', name: 'old', bytes: 2048, modified: 1_700_000_000 }, { path: 'stricter.ovexp.json', name: 'stricter', bytes: 4096, modified: 1_800_000_000 }], bytes: 6144, deleted: [] },
      experiment_delete: { experiments: [{ path: 'stricter.ovexp.json', name: 'stricter', bytes: 4096, modified: 1_800_000_000 }], bytes: 4096, deleted: ['old.ovexp.json'] },
    };
    render(BottomPanel, { model });
    await fireEvent.click(screen.getByTestId('experiment-older'));
    await waitFor(() => screen.getByTestId('experiment-cleanup'));
    expect(asked(backend).at(-1)).toEqual({ op: 'experiments', folder: 'C:/sets' });
    expect(screen.getAllByTestId('experiment-entry').map((e) => e.textContent)).toEqual([expect.stringContaining('old.ovexp.json'), expect.stringContaining('stricter.ovexp.json')]);
    expect(screen.getByTestId<HTMLButtonElement>('experiment-delete').disabled).toBe(true);
    await fireEvent.click(screen.getByLabelText('Choose old.ovexp.json'));
    await fireEvent.click(screen.getByTestId('experiment-delete'));
    // Nothing goes before the question named it.
    expect(asked(backend).some((r) => r.op === 'experiment_delete')).toBe(false);
    expect(screen.getAllByTestId('experiment-confirm-file').map((e) => e.textContent)).toEqual(['old.ovexp.json']);
    expect(screen.getByTestId('experiment-confirm').textContent).toContain('cannot be undone');
    await fireEvent.click(screen.getByTestId('experiment-delete-confirm'));
    await waitFor(() => expect(asked(backend).at(-1)).toEqual({ op: 'experiment_delete', folder: 'C:/sets', paths: ['old.ovexp.json'] }));
    await waitFor(() => expect(screen.getAllByTestId('experiment-entry')).toHaveLength(1));
    expect(model.notice).toContain('old.ovexp.json');
    // The experiment that is open was not deleted and stays open.
    expect(model.experiment.view).not.toBeNull();
  });
});
