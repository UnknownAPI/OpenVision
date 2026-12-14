// The dataset panel: a dataset is created and filled through `DatasetEdit`s,
// a sample shown in the editor becomes the run input, samples are stepped
// through, classified by hand, and run as a batch whose outcomes stay apart
// from the expected classifications.
import { beforeAll, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import BottomPanel from './BottomPanel.svelte';

beforeAll(registerBuiltins);

async function withDataset() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  model.bottomTab = 'dataset';
  render(BottomPanel, { model });
  await fireEvent.click(screen.getByTestId('dataset-new'));
  await waitFor(() => expect(screen.getByTestId('dataset-name').textContent).toBe('parts'));
  await fireEvent.click(screen.getByTestId('dataset-import'));
  await waitFor(() => expect(screen.getByTestId('sample-s000001')).toBeTruthy());
  return { backend, model };
}

describe('the dataset panel', () => {
  it('creates a dataset, imports a folder and lists its samples sorted with stable ids', async () => {
    const { backend } = await withDataset();
    expect(backend.callsTo('pickDatasetPath')).toEqual([[true]]);
    expect(backend.callsTo('newDataset')).toEqual([['parts.ovdata.json', 'parts']]);
    expect(backend.callsTo('editDataset')).toEqual([[{ op: 'import_folder', folder: '/images' }]]);
    const names = [...document.querySelectorAll('[data-testid^="sample-s"]')].map((row) => row.querySelector('button')?.textContent?.trim());
    expect(names).toEqual(['debris', 'missing', 'nominal']);
    // The workflow's only string input and only boolean output are used.
    expect((screen.getByTestId('dataset-input') as HTMLSelectElement).value).toBe('image_path');
    expect((screen.getByTestId('dataset-verdict') as HTMLSelectElement).value).toBe('pass');
  });

  it('imports chosen files and shows a thumbnail of every sample', async () => {
    // Without layout, nothing intersects: every row counts as in view.
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        constructor(private readonly report: (entries: { isIntersecting: boolean }[]) => void) {}
        observe() {
          this.report([{ isIntersecting: true }]);
        }
        disconnect() {}
      },
    );
    const { backend } = await withDataset();
    await waitFor(() => expect(document.querySelectorAll('[data-testid^="thumbnail-"][data-state="loaded"]')).toHaveLength(3));
    expect(backend.callsTo('fetchThumbnail').map(([sample]) => sample).sort()).toEqual(['s000001', 's000002', 's000003']);
    await fireEvent.click(screen.getByTestId('dataset-import-files'));
    await waitFor(() => expect(backend.callsTo('editDataset').at(-1)).toEqual([{ op: 'import_files', files: ['/more/extra.png'] }]));
    await waitFor(() => expect(document.querySelectorAll('[data-testid^="thumbnail-"][data-state="loaded"]')).toHaveLength(4));
    // Thumbnails already loaded are not fetched again.
    expect(backend.callsTo('fetchThumbnail')).toHaveLength(4);
    // A cancelled dialog imports nothing.
    backend.imageFiles = null;
    await fireEvent.click(screen.getByTestId('dataset-import-files'));
    expect(backend.callsTo('editDataset')).toHaveLength(2);
    vi.unstubAllGlobals();
  });

  it('shows a dataset the application was started with', async () => {
    const backend = new FakeBackend();
    backend.dataset = {
      path: 'parts.ovdata.json',
      dataset: { name: 'started', samples: [], next_id: 1 },
      files: {},
      check: { missing: [], changed: [] },
    } as unknown as typeof backend.dataset;
    const model = new AppModel(backend);
    await model.init();
    model.bottomTab = 'dataset';
    render(BottomPanel, { model });
    expect(screen.getByTestId('dataset-name').textContent).toBe('started');
    expect(backend.callsTo('openDataset')).toEqual([]);
  });

  it('shows a sample in the editor: its file becomes the run input and the workflow runs; arrows step', async () => {
    const { backend, model } = await withDataset();
    await fireEvent.click(screen.getByLabelText('Show sample nominal'));
    await waitFor(() => expect(backend.callsTo('runWorkflow')).toHaveLength(1));
    // The list stays in view while samples are stepped through.
    await waitFor(() => expect(model.bottomTab).toBe('dataset'));
    expect(backend.callsTo('updateLayout')).toEqual([[{ op: 'set_run_input', id: 'image_path', value: '/data/nominal.pgm' }]]);
    expect(model.datasets.selected).toBe('s000003');

    // Up goes to the sample above in the list, and runs it.
    await fireEvent.keyDown(await screen.findByTestId('dataset-panel'), { key: 'ArrowUp' });
    await waitFor(() => expect(backend.callsTo('runWorkflow')).toHaveLength(2));
    expect(backend.callsTo('updateLayout')[1]).toEqual([{ op: 'set_run_input', id: 'image_path', value: '/data/missing.pgm' }]);
    await waitFor(() => expect(model.bottomTab).toBe('dataset'));
    // At the end of the list, nothing more happens.
    await fireEvent.click(await screen.findByLabelText('Next sample'));
    await waitFor(() => expect(backend.callsTo('runWorkflow')).toHaveLength(3));
    await waitFor(() => expect(model.bottomTab).toBe('dataset'));
    await fireEvent.click(await screen.findByLabelText('Next sample'));
    expect(backend.callsTo('runWorkflow')).toHaveLength(3);
    expect(model.datasets.selected).toBe('s000003');
  });

  it('classifies and tags samples by hand, and filters by them', async () => {
    const { backend, model } = await withDataset();
    await fireEvent.change(screen.getByLabelText('Expected for nominal'), { target: { value: 'good' } });
    await fireEvent.change(screen.getByLabelText('Expected for debris'), { target: { value: 'defective' } });
    await waitFor(() => expect(model.datasets.view?.dataset.samples.find((s) => s.name === 'debris')?.expected).toBe('defective'));
    await fireEvent.click(screen.getByLabelText('Show sample debris'));
    const tag = await screen.findByLabelText('Add a tag to debris');
    await fireEvent.input(tag, { target: { value: 'night shift' } });
    await fireEvent.keyDown(tag, { key: 'Enter' });
    await waitFor(() => expect(screen.getByTitle('Remove tag night shift')).toBeTruthy());
    expect(backend.callsTo('editDataset').slice(1)).toEqual([
      [{ op: 'set_expected', sample: 's000003', expected: 'good' }],
      [{ op: 'set_expected', sample: 's000001', expected: 'defective' }],
      [{ op: 'set_tag', sample: 's000001', tag: 'night shift', present: true }],
    ]);

    await fireEvent.change(screen.getByLabelText('Filter by expected'), { target: { value: 'good' } });
    expect(model.datasets.samples.map((s) => s.name)).toEqual(['nominal']);
    await fireEvent.change(screen.getByLabelText('Filter by expected'), { target: { value: '' } });
    await fireEvent.change(screen.getByLabelText('Filter by tag'), { target: { value: 'night shift' } });
    expect(model.datasets.samples.map((s) => s.name)).toEqual(['debris']);
  });

  it('runs a batch: accepted, rejected and invalid stay apart, and expectations are not changed', async () => {
    const { backend, model } = await withDataset();
    await fireEvent.change(screen.getByLabelText('Expected for nominal'), { target: { value: 'good' } });
    await fireEvent.change(screen.getByLabelText('Expected for debris'), { target: { value: 'defective' } });
    backend.batchOutcomes = { debris: 'accepted', missing: 'invalid', nominal: 'accepted' };
    await fireEvent.click(screen.getByTestId('batch-run'));
    await waitFor(() => expect(screen.getByTestId('batch-counts').textContent).toContain('2 accepted'));
    expect(backend.callsTo('runBatch')).toEqual([[{ input: 'image_path', verdict: 'pass', samples: [] }]]);
    const counts = screen.getByTestId('batch-counts').textContent ?? '';
    expect(counts).toContain('0 rejected');
    expect(counts).toContain('1 invalid');
    // A defective part accepted is an escape: shown, never written back.
    expect(counts).toContain('1 disagree with expected');
    // Against the labels, as `ov batch` and MCP report it (`by_expected`).
    expect(screen.getByTestId('batch-expected-good').textContent).toContain('1 accepted');
    expect(screen.getByTestId('batch-expected-defective').textContent).toContain('1 accepted');
    expect(within(screen.getByTestId('outcome-s000002')).getByText('invalid')).toBeTruthy();
    expect(screen.getByTestId('outcome-s000002').textContent).toContain('localization-failed');
    expect(screen.getByTestId('outcome-s000001').textContent).toContain('≠ expected');
    expect(model.datasets.view?.dataset.samples.find((s) => s.name === 'debris')?.expected).toBe('defective');
    // Only the edits the person made were sent: the import and two classifications.
    expect(backend.callsTo('editDataset')).toHaveLength(3);
  });

  it('a batch over a filtered list runs only the listed samples, and can be cancelled', async () => {
    const { backend } = await withDataset();
    await fireEvent.input(screen.getByLabelText('Filter samples by name'), { target: { value: 'n' } });
    let open!: () => void;
    backend.batchGate = new Promise((resolve) => (open = resolve));
    await fireEvent.click(screen.getByTestId('batch-run'));
    await waitFor(() => expect(screen.getByTestId('batch-progress').textContent).toBe('0 of 2'));
    await fireEvent.click(screen.getByTestId('batch-cancel'));
    open();
    await waitFor(() => expect(screen.getByTestId('batch-counts').textContent).toContain('2 cancelled'));
    expect(backend.callsTo('cancelBatch')).toHaveLength(1);
    expect(backend.callsTo('runBatch')).toEqual([[{ input: 'image_path', verdict: 'pass', samples: ['s000002', 's000003'] }]]);
  });

  it('classifies by an outcome output into the outcomes of the dataset, unknown apart from invalid', async () => {
    const backend = new FakeBackend();
    backend.doc = structuredClone(backend.doc);
    backend.doc.workflow.outputs['outcome'] = { description: 'The outcome id.', source: { node: 'compare', port: 'result' }, type: 'core.string' } as never;
    const model = new AppModel(backend);
    await model.init();
    model.bottomTab = 'dataset';
    render(BottomPanel, { model });
    await fireEvent.click(screen.getByTestId('dataset-new'));
    await fireEvent.click(await screen.findByTestId('dataset-import'));
    await waitFor(() => expect(screen.getByTestId('sample-s000001')).toBeTruthy());
    // Without outcome definitions the batch classifies by the verdict.
    expect((screen.getByTestId('dataset-outcome') as HTMLSelectElement).value).toBe('');
    // The dataset defines outcomes (as a manifest of format version 2 does).
    backend.dataset!.dataset.outcomes = [
      { id: 'good', name: 'Good', color: '#22c55e', order: 0, severity: 0, acceptance: 'accept', description: '' },
      { id: 'unknown', name: 'Unknown', color: '#a855f7', order: 1, severity: 1, acceptance: 'review', description: 'A person decides.' },
    ];
    await fireEvent.change(screen.getByLabelText('Expected for nominal'), { target: { value: 'good' } });
    await waitFor(() => expect(screen.getByTestId('expected-outcome-s000003')).toBeTruthy());
    expect((screen.getByTestId('dataset-outcome') as HTMLSelectElement).value).toBe('outcome');
    await fireEvent.change(screen.getByTestId('expected-outcome-s000003'), { target: { value: 'unknown' } });
    await waitFor(() => expect(backend.callsTo('editDataset').at(-1)).toEqual([{ op: 'set_expected_outcome', sample: 's000003', outcome: 'unknown' }]));

    backend.batchClassifications = { nominal: 'unknown' };
    backend.batchOutcomes = { missing: 'invalid' };
    await fireEvent.click(screen.getByTestId('batch-run'));
    await waitFor(() => expect(screen.getByTestId('batch-counts').textContent).toContain('1 Unknown'));
    expect(backend.callsTo('runBatch')[0]).toEqual([{ input: 'image_path', verdict: null, outcome: 'outcome', samples: [] }]);
    const counts = screen.getByTestId('batch-counts').textContent ?? '';
    expect(counts).toContain('1 Good');
    expect(counts).toContain('1 invalid');
    expect(counts).not.toContain('accepted');
    expect(screen.getByTestId('outcome-s000003').textContent).toContain('Unknown');
    expect(screen.getByTestId('outcome-s000002').textContent).toContain('invalid');
    // Back to the verdict: the batch asks for no outcome.
    await fireEvent.change(screen.getByTestId('dataset-outcome'), { target: { value: '' } });
    await fireEvent.click(screen.getByTestId('batch-run'));
    await waitFor(() => expect(backend.callsTo('runBatch')).toHaveLength(2));
    expect(backend.callsTo('runBatch')[1]).toEqual([{ input: 'image_path', verdict: 'pass', samples: [] }]);
  });

  it('removes a sample only after confirmation; the image file is not touched', async () => {
    const { backend, model } = await withDataset();
    backend.confirmAnswer = false;
    await fireEvent.click(screen.getByLabelText('Remove sample missing'));
    await waitFor(() => expect(backend.callsTo('confirm')).toHaveLength(1));
    expect(model.datasets.view?.dataset.samples).toHaveLength(3);
    backend.confirmAnswer = true;
    await fireEvent.click(screen.getByLabelText('Remove sample missing'));
    await waitFor(() => expect(model.datasets.view?.dataset.samples).toHaveLength(2));
    expect(backend.callsTo('editDataset').at(-1)).toEqual([{ op: 'remove', samples: ['s000002'] }]);
  });

  it('lists what the batch got wrong, and says why a click can do nothing', async () => {
    const { backend, model } = await withDataset();
    const results = (['s000001', 's000002', 's000003'] as const).map((sample, i) => ({ sample, name: sample, expected: 'good', outcome: i === 2 ? 'invalid' : 'rejected', agrees: i === 0 ? false : null }));
    model.datasets.report = { results } as never;
    await fireEvent.click(await screen.findByTestId('batch-wrong'));
    const listed = () => [...document.querySelectorAll('[data-testid^="sample-s"]')].map((row) => row.getAttribute('data-testid'));
    expect(listed()).toEqual(['sample-s000001']);
    await fireEvent.change(screen.getByTestId('dataset-said'), { target: { value: 'invalid' } });
    expect(listed()).toEqual(['sample-s000003']);
    await fireEvent.change(screen.getByTestId('dataset-said'), { target: { value: '' } });
    expect(listed()).toHaveLength(3);

    const { image_path: _, ...others } = model.doc!.workflow.inputs;
    model.doc = { ...model.doc!, workflow: { ...model.doc!.workflow, inputs: others } };
    const ran = backend.callsTo('runWorkflow').length;
    await model.datasets.select('s000001');
    expect(model.notice).toContain('no input that takes the name of a picture');
    expect(backend.callsTo('runWorkflow')).toHaveLength(ran);
  });

  it('draws of a long list only what is looked at', async () => {
    const { model } = await withDataset();
    const view = model.datasets.view!;
    const one = view.dataset.samples[0]!;
    const samples = Array.from({ length: 5000 }, (_, i) => ({ ...one, id: `s${String(i + 1).padStart(6, '0')}`, name: `part ${i}` }));
    model.datasets.view = { ...view, dataset: { ...view.dataset, samples } };
    await waitFor(() => expect(screen.getByTestId('sample-s000001')).toBeTruthy());
    const rows = () => document.querySelectorAll('[data-testid^="sample-s"]').length;
    await waitFor(() => expect(rows()).toBeLessThan(40));
    const list = screen.getByRole('table').parentElement!;
    list.scrollTop = 46 * 2500;
    await fireEvent.scroll(list);
    expect(screen.getByTestId('sample-s002501')).toBeTruthy();
    expect(screen.getByTestId('sample-s002501').getAttribute('aria-rowindex')).toBe('2502');
    expect(rows()).toBeLessThan(40);
  });
});
