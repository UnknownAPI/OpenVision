// The Training Studio on what the real service answered for two small
// experiments (`fixtures/training-answers.json`).
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import DatasetStudio from '$lib/data/DatasetStudio.svelte';
import { changes } from '$lib/state/train.svelte';
import { curvePlots, duration, size, sweepValues } from './show';

let backend: FakeBackend;
let model: AppModel;

beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  backend.data.answers.overview = backend.data.training.overview;
  model = new AppModel(backend);
  await model.init();
  await model.data.enter();
  await model.data.openAt('C:/sets/sides');
  render(DatasetStudio, { model });
  await fireEvent.click(at('data-tab-train'));
  await waitFor(() => expect(model.data.train.experiments.length).toBeGreaterThan(0));
});

const at = (id: string) => screen.getByTestId(id);
const text = (id: string) => at(id).textContent?.replace(/\s+/g, ' ').trim() ?? '';
const click = (id: string) => fireEvent.click(at(id));
const choose = (id: string, value: string) => fireEvent.change(at(id), { target: { value } });
const asked = <T = Record<string, unknown>>(op: string) => backend.data.callsTo(op) as T[];
const settled = () => waitFor(() => expect(model.data.busy).toBeNull());

async function written(): Promise<void> {
  await waitFor(() => expect(model.data.train.fits.length).toBeGreaterThan(0));
  await choose('train-task', 'classification');
  await waitFor(() => expect(at('train-start')).toBeTruthy());
}

describe('a training that goes on', () => {
  it('keeps the epochs to come their place, so that no curve moves when a number arrives', async () => {
    const state = backend.data.training.experiment!.state;
    Object.assign(state, { status: 'running', progress: { stage: 'training', epoch: 2, epochs: 40, done: 0, of: 0, remaining_seconds: null }, outcome: null });
    await click('experiment-t0001');
    await waitFor(() => expect(at('experiment-curves')).toBeTruthy());
    const ticks = [...at('experiment-curves').querySelector('svg[role="img"], svg[width="320"]')!.querySelectorAll('text')].map((t) => t.textContent);
    expect(ticks).toContain('40');
    expect(screen.getAllByTestId('plot-mark')[0]!.textContent).toBe('best');
    model.data.train.stop();
  });
});

describe('where the work stands', () => {
  it('says what waits next, and leads to the samples meant', async () => {
    await waitFor(() => expect(text('journey-next')).toBe('Next: Annotate 6 samples'));
    await click('data-journey');
    expect(at('journey-train').dataset.standing).toBe('done');
    expect(text('journey-improve')).toBe('Look at 3 chosen samples');
    await click('journey-annotate');
    await waitFor(() => expect(model.data.tab).toBe('annotate'));
    expect(model.data.conditions).toEqual([{ is: 'any', of: [{ is: 'status', status: 'unannotated' }] }]);
    await click('journey-freeze');
    expect(at('data-freeze-message')).toBeTruthy();
  });

  it('goes on with the version that was just made', async () => {
    backend.data.answers.freeze = { ...backend.data.training.overview.versions[0]! };
    expect(await model.data.freeze('More', false, false)).toBe('v0001');
    await waitFor(() => expect(at('made-evaluate')).toBeTruthy());
    await click('made-evaluate');
    await waitFor(() => expect((at('study-version') as HTMLSelectElement).value).toBe('v0001'));
    expect(screen.queryByTestId('made-train')).toBeNull();
  });
});

describe('a new training', () => {
  it('offers the tasks the version has labels for, and says what the others miss', async () => {
    await waitFor(() => expect(text('train-fits')).toContain('classification'));
    const option = (task: string) => at('train-task').querySelector<HTMLOptionElement>(`option[value="${task}"]`)!;
    expect(option('classification').disabled).toBe(false);
    expect(option('detection').disabled).toBe(true);
    expect(option('detection').title).not.toBe('');
  });

  it('is written down and started with what was chosen', async () => {
    await written();
    expect(text('train-kept')).toContain('never sent to a training: test');
    // The part for tests cannot be chosen to learn from.
    const test = at('train-training').querySelector<HTMLOptionElement>('option[value="test"]')!;
    expect(test.disabled).toBe(true);
    await fireEvent.input(at('train-name'), { target: { value: 'First' } });
    await choose('train-class-right', '');
    await click('train-weak');
    await click('train-start');
    await waitFor(() => expect(asked('start')).toHaveLength(1));
    const [{ definition }] = asked<{ definition: Record<string, unknown> & { data: Record<string, unknown> } }>('create') as [{ definition: Record<string, unknown> & { data: Record<string, unknown> } }];
    expect(definition.name).toBe('First');
    expect(definition.data.classes).toEqual({ right: null });
    expect(definition.data.trust).toMatchObject({ weak: { minimum_score: 0.8, weight: 0.3 } });
    expect(definition.data.test).toEqual(['test']);
    await waitFor(() => expect(at('experiment')).toBeTruthy());
  });

  it('keeps what is wrong where it was written', async () => {
    await written();
    backend.data.failures.set('review', { kind: 'invalid-parameter', message: '`epochs` is at least 1' });
    await click('train-check');
    await settled();
    expect(text('data-error')).toContain('`epochs` is at least 1');
    expect(at('train-form')).toBeTruthy();
    await click('train-check');
    await waitFor(() => expect(text('train-review')).toContain('36 samples'));
    // Another value has to be checked again.
    await fireEvent.input(at('train-name'), { target: { value: 'Other' } });
    expect(screen.queryByTestId('train-review')).toBeNull();
  });

  it('adds variations with ranges', async () => {
    await written();
    const steps = [...at('train-variation-add').querySelectorAll('option')].map((o) => o.value).filter(Boolean);
    expect(steps.length).toBeGreaterThan(0);
    await choose('train-variation-add', steps[0]!);
    await waitFor(() => expect(model.data.train.definition?.data.augmentation?.recipe.steps).toHaveLength(1));
    await choose('train-copies', '3');
    expect(model.data.train.definition?.data.augmentation?.copies).toBe(3);
    expect(text('train-variations')).toContain('3 variants per image');
  });

  it('says what to install, and installs nothing', async () => {
    const found = backend.data.training.environment!;
    found.environment = null;
    found.problem = 'its Python environment is missing';
    found.setup = [{ id: 'cpu', title: 'On the processor', command: ['uv', 'sync'], download_mb: 130, disk_mb: 720, needs: 'uv', sources: ['pypi.org'] }] as unknown as typeof found.setup;
    model.data.train.environments = {};
    await written();
    await waitFor(() => expect(text('train-cannot')).toContain('environment is missing'));
    await model.data.train.computer('example.training');
    await waitFor(() => expect(text('train-setup-cpu')).toContain('about 130 MB from pypi.org'));
    expect(text('train-setup-cpu')).toContain('Run this command');
  });
});

describe('an experiment', () => {
  const open = async () => {
    await click('experiment-t0001');
    await waitFor(() => expect(text('experiment-status')).toBe('exported'));
  };

  it('shows curves, numbers and checkpoints', async () => {
    await open();
    expect(at('experiment-curves').childElementCount).toBeGreaterThan(0);
    expect(text('experiment-checkpoints')).toContain('best');
    expect(text('experiment-metrics')).toContain('accuracy');
  });

  it('has no curve where nothing is learned step by step', async () => {
    backend.data.training.curves = {};
    const all = backend.data.training.backends!;
    for (const a of all.flatMap((b) => b.architectures)) a.learns = false;
    model.data.train.backends = structuredClone(all);
    await open();
    expect(screen.queryByTestId('experiment-curves')).toBeNull();
    expect(text('experiment-no-curves')).toContain('no epochs or loss');
  });

  it('is duplicated with only what is changed', async () => {
    await open();
    await click('experiment-copy');
    await waitFor(() => expect(text('train-original')).toContain('t0001'));
    await waitFor(() => expect(at('train-start')).toBeTruthy());
    const d = model.data.train.definition!;
    model.data.train.change({ parameters: { ...d.parameters, epochs: 20 } as typeof d.parameters });
    await waitFor(() => expect(at('train-create')).toBeTruthy());
    await click('train-create');
    await waitFor(() => expect(asked('duplicate')).toEqual([{ op: 'duplicate', experiment: 't0001', changes: [{ path: 'parameters.epochs', value: 20 }] }]));
    expect(asked('start')).toHaveLength(0);
  });

  it('asks before pictures leave this computer', async () => {
    await click('experiment-t0003');
    backend.data.training.experiment!.state.status = 'draft';
    await model.data.train.open('t0001');
    await waitFor(() => expect(at('experiment-start')).toBeTruthy());
    backend.data.failures.set('start', { kind: 'transfer-not-allowed', message: 'nobody has allowed it' });
    backend.data.training.transfer = { backend: 'lab', place: 'lab.example', data: 'x', pictures: 48, bytes: 2_400_000 } as unknown as NonNullable<typeof backend.data.training.transfer>;
    await click('experiment-start');
    await waitFor(() => expect(text('experiment-transfer')).toContain('48 pictures, 2.4 MB, to lab.example'));
    expect(asked('transfer')).toEqual([{ op: 'transfer', experiment: 't0001' }]);
    await click('experiment-transfer-allow');
    await waitFor(() => expect(asked('start')).toHaveLength(2));
    expect(asked('transfer')[1]).toEqual({ op: 'transfer', experiment: 't0001', allow: true });
  });

  it('is compared with others, and says whether the numbers compare', async () => {
    await click('train-mark-t0001');
    await click('train-mark-t0002');
    await click('train-compare');
    await waitFor(() => expect(text('comparison-differences')).toContain('learning_rate'));
    expect(asked('compare')).toEqual([{ op: 'compare', experiments: ['t0001', 't0002'] }]);
    expect(screen.queryByTestId('comparison-other-data')).toBeNull();
  });
});

describe('a model', () => {
  const open = async () => {
    await click('model-m0001');
    await waitFor(() => expect(text('model-stage')).not.toBe(''));
  };

  it('says how it was proven and what is known of it', async () => {
    await open();
    expect(text('model-proof')).toContain('Yes');
    expect(text('model-evidence')).toContain('e0001');
    expect(text('model-evidence')).not.toContain('Not independent');
  });

  it('is released by a person who was asked', async () => {
    await open();
    backend.confirm = vi.fn(() => Promise.resolve(false));
    await click('model-approve');
    expect(asked('approve')).toHaveLength(0);
    backend.confirm = vi.fn(() => Promise.resolve(true));
    await fireEvent.input(at('model-note'), { target: { value: 'tested' } });
    await click('model-approve');
    await waitFor(() => expect(asked('approve')).toEqual([{ op: 'approve', model: 'm0001', note: 'tested' }]));
  });

  it('is evaluated on a part a person chooses', async () => {
    await open();
    await choose('model-partition', 'test');
    await click('model-evaluate');
    await waitFor(() => expect(asked('evaluate')).toEqual([{ op: 'evaluate', model: 'm0001', query: { condition: { is: 'partition', partition: 'test' } } }]));
  });
});

describe('what to annotate next', () => {
  it('asks for a model only where the rating needs one', async () => {
    await click('select-new');
    expect((at('select-do') as HTMLButtonElement).disabled).toBe(false);
    const selectors = model.data.train.selectors;
    const asks = selectors.find((s) => s.needs.some((n) => n !== 'vectors'))!;
    await choose('select-by', asks.id);
    expect((at('select-do') as HTMLButtonElement).disabled).toBe(true);
    await choose('select-model', 'm0001');
    if (asks.needs.includes('second_opinion')) return;
    expect((at('select-do') as HTMLButtonElement).disabled).toBe(false);
  });

  it('never offers a part for tests', async () => {
    await click('select-new');
    const offered = [...at('select-among').querySelectorAll('option')].map((o) => o.value);
    expect(offered).toContain('training');
    expect(offered).not.toContain('test');
  });

  it('is annotated one after the other, and leads back to the queue as it is then', async () => {
    await click('selection-s0001');
    await waitFor(() => expect(text('queue-open')).toBe('3 of 3 to review'));
    const chosen = model.data.train.queue!.selection.chosen.map((c) => c.sample);
    await click(`queue-annotate-${chosen[1]}`);
    await waitFor(() => expect(model.data.annotate.id).not.toBeNull());
    expect(model.data.conditions).toEqual([{ is: 'listed', samples: chosen }]);
    expect(text('data-back')).toBe('Train · s0001');
    const before = asked('queue').length;
    await click('data-back');
    await waitFor(() => expect(at('queue')).toBeTruthy());
    expect(asked('queue').length).toBeGreaterThan(before);
    expect(model.data.conditions).toEqual([]);
  });

  it('is a queue with reasons that a person works off', async () => {
    await click('select-new');
    await click('select-do');
    await waitFor(() => expect(text('queue-open')).toBe('3 of 3 to review'));
    const chosen = model.data.train.queue!.selection.chosen[0]!;
    expect(text(`queue-${chosen.sample}`)).toContain(chosen.why[0]!);
    expect(text('queue-population')).toContain('12 are locked');
    await click(`queue-skip-${chosen.sample}`);
    await waitFor(() => expect(asked('decide')[0]).toMatchObject({ samples: [chosen.sample], decided: 'skipped' }));
  });
});

describe('words and charts', () => {
  it('finds what differs, as paths of the service', () => {
    const from = { seed: 1, data: { trust: { weak: 1 }, version: 'v1' }, parameters: { a: 1 } };
    expect(changes(from, { seed: 2, data: { trust: { weak: 2 }, version: 'v1' }, parameters: { a: 1, b: [1] } })).toEqual([
      { path: 'seed', value: 2 },
      { path: 'data.trust', value: { weak: 2 } },
      { path: 'parameters.b', value: [1] },
    ]);
    expect(changes({ a: 1 }, {})).toEqual([{ path: 'a', value: null }]);
  });
  it('puts the same number of both parts into one chart, the loss first', () => {
    const plots = curvePlots({ 'validation.accuracy': [[1, 0.5]], 'training.loss': [[1, 2]], 'validation.loss': [[1, 3]] });
    expect(plots.map((p) => [p.title, p.series.map((s) => s.label)])).toEqual([
      ['loss', ['training', 'validation']],
      ['accuracy', ['validation']],
    ]);
  });
  it('reads values and writes sizes', () => {
    expect(sweepValues('0.1, 1e-3, sgd,, true')).toEqual([0.1, 0.001, 'sgd', true]);
    expect([duration(12.34), duration(300), duration(7500)]).toEqual(['12 s', '5 min', '2 h 5 min']);
    expect([size(1500), size(2_400_000)]).toEqual(['1.5 kB', '2.4 MB']);
  });
});
