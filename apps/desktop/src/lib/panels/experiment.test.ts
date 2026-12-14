// What is not saved is set aside, run on both sides and taken over. The
// answers are those of the real service.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import answers from '../../test/fixtures/workbench-answers.json';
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
