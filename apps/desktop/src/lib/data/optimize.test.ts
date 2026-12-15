// Looking for better settings in the Evaluate tab (docs/optimization.md),
// with what the real service answered for a small search.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { Definition } from '$lib/bindings/optimization/Definition';
import type { OptimizationView } from '$lib/bindings/optimization/OptimizationView';
import { AppModel } from '$lib/state/app.svelte';
import { inDataset, numberIn, settingId, usualValues } from '$lib/state/optimize.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { optimizeAnswers } from '../../test/fake-data';
import DatasetStudio from './DatasetStudio.svelte';

let backend: FakeBackend;
let model: AppModel;
for (const side of ['clientWidth', 'clientHeight'] as const) vi.spyOn(HTMLElement.prototype, side, 'get').mockReturnValue(800);

beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  backend.data.searches = optimizeAnswers();
  model = new AppModel(backend);
  await model.init();
  await model.data.enter();
  await model.data.openAt('C:/sets/plates');
  render(DatasetStudio, { model });
  await fireEvent.click(at('data-tab-evaluate'));
  await waitFor(() => expect(at('optimization-o0001')).toBeTruthy());
});

const at = (id: string) => screen.getByTestId(id);
const text = (id: string) => at(id).textContent?.replace(/\s+/g, ' ').trim() ?? '';
const click = (id: string) => fireEvent.click(at(id));
const ran = (): OptimizationView => backend.data.searches.optimization!;
const best = () => backend.data.searches.trial!.trial.number;

async function opened(): Promise<void> {
  await click('optimization-o0001');
  await waitFor(() => expect(at('trials')).toBeTruthy());
}

describe('a search written down from a study', () => {
  async function draft(): Promise<void> {
    await click('study-e0001');
    await waitFor(() => expect(at('study-improve')).toBeTruthy());
    await click('study-improve');
    await waitFor(() => expect(at('optimize-form')).toBeTruthy());
  }

  it('lets the settings of the workflow vary that the person chooses, and starts', async () => {
    await draft();
    expect(at('optimize-start')).toHaveProperty('disabled', true);
    await fireEvent.input(at('optimize-name'), { target: { value: 'Less dust' } });
    const row = at('vary-input level');
    await fireEvent.click(row.querySelector('input[type=checkbox]')!);
    await fireEvent.change(at('vary-from'), { target: { value: '20' } });
    await fireEvent.change(at('vary-to'), { target: { value: '220' } });
    await fireEvent.input(at('optimize-trials'), { target: { value: '12' } });
    await click('optimize-start');
    await waitFor(() => expect(backend.data.callsTo('run')).toEqual([{ op: 'run', optimization: 'o0001' }]));
    const asked = (backend.data.callsTo('create')[0] as { definition: Definition }).definition;
    expect(asked.parameters).toEqual([{ id: 'level', at: { is: 'input', input: 'level' }, values: { are: 'integer', minimum: 20, maximum: 220 } }]);
    expect(asked.budget).toEqual({ trials: 12 });
    // That of the study, with its gates: a search is judged as a study is.
    const study = backend.data.answers.study!.record.definition;
    // Its workflow lies beside the dataset, wherever this program runs.
    expect(asked.evaluation).toMatchObject({ version: study.version, predictions: { ...study.predictions, path: inDataset('C:/sets/plates', (study.predictions as { path: string }).path) } });
    await waitFor(() => expect(at('optimization').dataset.status).toBe('ended'));
  });

  it('offers no locked partition', async () => {
    await draft();
    const offered = [...(at('optimize-partition') as HTMLSelectElement).options].map((o) => o.value);
    const locked = backend.data.answers.overview!.header.partitions.filter((p) => p.locked).map((p) => p.id);
    expect(offered.filter((o) => locked.includes(o))).toEqual([]);
    expect(offered.length).toBeGreaterThan(0);
  });

  it('refuses an end before the beginning', async () => {
    await draft();
    await fireEvent.input(at('optimize-name'), { target: { value: 'x' } });
    await fireEvent.click(at('vary-input level').querySelector('input[type=checkbox]')!);
    await fireEvent.change(at('vary-to'), { target: { value: '-5' } });
    expect(text('optimize-form')).toContain('the end must be above the beginning');
    expect(at('optimize-start')).toHaveProperty('disabled', true);
  });
});

describe('what a search found', () => {
  it('shows every trial, and first the settings there are', async () => {
    await opened();
    const trials = backend.data.searches.trials!;
    expect(at('trials').querySelectorAll('tbody tr')).toHaveLength(trials.trials.length);
    expect(text('trial-1')).toContain('baseline');
    await waitFor(() => expect(text(`trial-${best()}`)).toContain('Pareto-optimal'));
    expect(text('optimize-done')).toBe(`${ran().done} of ${ran().of} trials`);
  });

  it('marks the dot of the trial that is looked at', async () => {
    await opened();
    expect(screen.queryAllByTestId('plot-chosen')).toHaveLength(0);
    await click(`trial-${best()}`);
    await waitFor(() => expect(screen.getAllByTestId('plot-chosen').length).toBeGreaterThan(0));
  });

  it('takes nothing over by itself: a person chooses, says why and opens the workflow', async () => {
    await opened();
    await click(`trial-${best()}`);
    await waitFor(() => expect(at('trial')).toBeTruthy());
    expect(at('trial-choose')).toHaveProperty('disabled', true);
    await fireEvent.input(at('trial-reason'), { target: { value: 'no dust' } });
    await click('trial-choose');
    await waitFor(() => expect(text('trial-chosen')).toContain('The workflow file is unchanged'));
    expect(backend.data.callsTo('select')).toEqual([{ op: 'select', optimization: 'o0001', trial: best(), reason: 'no dust' }]);
    expect(backend.callsTo('applyPatch')).toEqual([]);

    await click('trial-open');
    await waitFor(() => expect(backend.callsTo('applyPatch')).toEqual([[backend.data.searches.select!.patch]]));
    // An unsaved change in the editor, which can be undone.
    await waitFor(() => expect(model.bench.active.doc?.dirty).toBe(true));
    expect(backend.callsTo('saveDocument')).toEqual([]);
  });

  it('compares two trials sample by sample', async () => {
    await opened();
    await click(`trial-${best()}`);
    await waitFor(() => expect(at('trial')).toBeTruthy());
    await fireEvent.change(at('trial-against'), { target: { value: '1' } });
    await click('trial-compare');
    await waitFor(() => expect(at('trial-comparison')).toBeTruthy());
    expect(backend.data.callsTo('compare_trials')).toEqual([{ op: 'compare_trials', optimization: 'o0001', first: 1, second: best() }]);
  });

  it('can be stopped while another program runs it, and follows it', async () => {
    const running = { ...ran(), status: 'running' as const, done: 3 };
    backend.data.first.set('optimization', [running]);
    backend.data.searches.stop = { ...running, status: 'stopping' };
    await opened();
    expect(at('optimization').dataset.status).toBe('running');
    await click('optimize-stop');
    await waitFor(() => expect(at('optimization').dataset.status).toBe('stopping'));
    // It is asked again and has ended meanwhile.
    await waitFor(() => expect(at('optimization').dataset.status).toBe('ended'), { timeout: 3000 });
  });

  it('says in the list how far a running search is, as the search does', async () => {
    const running = { ...ran(), status: 'running' as const, done: 3 };
    const list = backend.data.searches.optimizations!;
    const line = list.optimizations.find((o) => o.id === 'o0001')!;
    backend.data.first.set('optimization', [running, running]);
    backend.data.first.set('optimizations', [list, { ...list, optimizations: list.optimizations.map((o) => (o === line ? { ...o, trials: 3, status: 'running' as const } : o)) }]);
    await opened();
    await waitFor(() => expect(text('optimization-o0001')).toContain('3 trials'), { timeout: 3000 });
    expect(text('optimization-o0001')).toContain('running');
  });

  it('says why an operation was refused', async () => {
    await opened();
    backend.data.failures.set('trial', { kind: 'unknown-trial', message: 'there is no such trial' });
    await click('trial-2');
    await waitFor(() => expect(text('data-error')).toContain('no such trial'));
  });
});

describe('settings', () => {
  it('vary around what they are, within what the node allows', () => {
    const base = { name: 'n', description: '', at: { is: 'input', input: 'n' } as const, ty: 'core.float' };
    const values = (a: object) => usualValues({ ...base, ...a } as never);
    expect(values({ value: 5 })).toEqual({ are: 'number', minimum: 0, maximum: 10 });
    expect(values({ value: 5, minimum: 2, maximum: 6 })).toEqual({ are: 'number', minimum: 2, maximum: 6 });
    expect(values({ value: 0, ty: 'core.int' })).toEqual({ are: 'integer', minimum: 0, maximum: 1 });
    expect(values({ value: { value: 2, unit: 'mm' }, ty: 'core.length' })).toEqual({ are: 'number', minimum: 0, maximum: 4, unit: 'mm' });
    expect(values({ value: true, ty: 'core.bool' })).toEqual({ are: 'flag' });
    expect(values({ value: 'a', choices: ['a', 'b'] })).toEqual({ are: 'choice', values: ['a', 'b'] });
    expect(values({ value: 'text', ty: 'core.string' })).toBeNull();
  });
  it('have names that rules can use', () => {
    expect(settingId({ is: 'constant', node: 'find.edge', input: 'max-count' } as never)).toBe('find_edge_max_count');
    expect(numberIn([1, 2])).toBeNull();
  });
  it('are of a workflow found from the dataset, not from where the program runs', () => {
    expect(inDataset('C:\\sets\\plates', '../find.ovflow.json')).toBe('C:/sets/find.ovflow.json');
    expect(inDataset('/sets/plates/', 'flows/find.ovflow.json')).toBe('/sets/plates/flows/find.ovflow.json');
    expect(inDataset('C:/sets/plates', 'D:\\find.ovflow.json')).toBe('D:\\find.ovflow.json');
  });
});
