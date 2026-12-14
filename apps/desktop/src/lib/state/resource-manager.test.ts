// The resource manager (ADR 0057), the Model Manager among its uses:
// creating a resource from a source file with a form built from the
// format's options schema, previewing it, saving it, referencing it, and
// checking and replacing the files a document's loader nodes read. Against
// the fake backend; nothing here knows a format.
import { describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import type { CatalogResourceFormat } from '$lib/bindings/CatalogResourceFormat';
import type { ResourceUse } from '$lib/bindings/ResourceUse';
import ResourceSummaryView from '$lib/panels/ResourceSummaryView.svelte';
import BottomPanel from '$lib/panels/BottomPanel.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { optionFields, optionsFrom, textFrom } from '$lib/state/resource-manager.svelte';
import { FakeBackend } from '../../test/fake-backend';

/** A format like the model format: every kind of option field. */
const MODEL: CatalogResourceFormat = {
  type: 'ai.model',
  format: 'openvision.model',
  version: 1,
  suffix: '.ovmodel.json',
  description: 'A model.',
  max_bytes: 8589934592,
  loader: {
    node: 'ai.model.open',
    path: 'path',
    pins: [
      { port: 'version', from: 'version' },
      { port: 'sha256', from: 'checksum' },
    ],
  },
  source: {
    suffixes: [],
    description: 'A model file.',
    options: {
      type: 'object',
      required: ['id', 'version'],
      properties: {
        id: { type: 'string', description: 'Stable identity.' },
        version: { type: 'string' },
        task: { type: 'string', enum: ['classification', 'detection', 'custom'] },
        labels: { type: 'array', items: { type: 'string' } },
        preprocessing: {
          type: 'object',
          description: 'How an image becomes the input.',
          required: ['input'],
          properties: {
            input: { type: 'string' },
            mean: { type: 'array', items: { type: 'number' } },
            resize: { type: 'object', properties: { mode: { type: 'string', enum: ['none', 'stretch'] }, width: { type: 'integer' } } },
          },
        },
        postprocessing: { type: 'object' },
        threads: { type: 'integer', default: 1 },
      },
    },
    presets: [
      {
        id: 'caffe',
        name: 'Caffe ImageNet',
        description: 'BGR, mean subtracted.',
        options: { task: 'classification', preprocessing: { input: 'data_0', mean: [104, 117, 123], resize: { mode: 'stretch', width: 224 } } },
      },
    ],
  },
};

async function setUp() {
  const backend = new FakeBackend();
  backend.catalog = { ...backend.catalog, resource_formats: [...backend.catalog.resource_formats, MODEL] };
  const model = new AppModel(backend);
  await model.init();
  return { backend, model };
}

function use(overrides: Partial<ResourceUse> = {}): ResourceUse {
  return {
    node: 'model',
    node_type: 'ai.model.open',
    path: 'models/1.0.0/part.ovmodel.json',
    info: null,
    error: null,
    pins: [],
    ...overrides,
  };
}

describe('option forms from a JSON Schema', () => {
  it('chooses a control per field and builds the options from text', () => {
    const fields = optionFields(MODEL.source!.options);
    // Objects with declared properties become their own fields (ADR 0058);
    // a free map stays JSON.
    expect(fields.map((f) => [f.key, f.kind, f.required])).toEqual([
      ['id', 'text', true],
      ['version', 'text', true],
      ['task', 'choice', false],
      ['labels', 'lines', false],
      ['preprocessing.input', 'text', true],
      ['preprocessing.mean', 'numbers', false],
      ['preprocessing.resize.mode', 'choice', false],
      ['preprocessing.resize.width', 'number', false],
      ['postprocessing', 'json', false],
      ['threads', 'number', false],
    ]);
    expect(fields.find((f) => f.key === 'threads')?.placeholder).toBe('1');
    const options = optionsFrom(fields, {
      id: ' acme.part ',
      version: '1.0.0',
      task: '',
      labels: 'good\r\nscratch\n\n',
      'preprocessing.input': 'data_0',
      'preprocessing.mean': '104, 117 123',
      'preprocessing.resize.width': '224',
      postprocessing: '{"decoder": "ai.classify"}',
      threads: '2',
    });
    expect(options).toEqual({
      id: 'acme.part',
      version: '1.0.0',
      labels: ['good', 'scratch'],
      preprocessing: { input: 'data_0', mean: [104, 117, 123], resize: { width: 224 } },
      postprocessing: { decoder: 'ai.classify' },
      threads: 2,
    });
    expect(textFrom(fields, options)).toMatchObject({ labels: 'good\nscratch', threads: '2', 'preprocessing.mean': '104, 117, 123', 'preprocessing.resize.width': '224' });
    expect(() => optionsFrom(fields, { postprocessing: '[1]' })).toThrow(/postprocessing: must be a JSON object/);
    expect(() => optionsFrom(fields, { threads: 'two' })).toThrow(/threads: not a number/);
    expect(() => optionsFrom(fields, { 'preprocessing.mean': '1, x' })).toThrow(/preprocessing.mean: not a list of numbers/);
  });
});

describe('the resource manager', () => {
  it('offers the formats that can be created from a source file', async () => {
    const { model } = await setUp();
    expect(model.resources.creatable.map((f) => f.format)).toEqual(['example.tolerance', 'openvision.model']);
  });

  it('previews without writing, then saves where the person picks and references the file', async () => {
    const { backend, model } = await setUp();
    const r = model.resources;
    r.choose('openvision.model');
    await r.pickSource();
    expect(backend.callsTo('pickSourcePath')).toEqual([[[]]]);
    expect(r.source).toBe('C:/work/part.onnx');
    // Required fields are named before anything is sent.
    expect(await r.runPreview()).toBe(false);
    expect(r.optionsError).toBe('required: id, version');
    expect(backend.callsTo('previewResource')).toHaveLength(0);
    r.setField('id', 'acme.part');
    r.setField('version', '1.0.0');
    r.setField('labels', 'good\nscratch');
    expect(await r.runPreview()).toBe(true);
    expect(backend.callsTo('previewResource')).toEqual([
      ['openvision.model', 'C:/work/part.onnx', { id: 'acme.part', version: '1.0.0', labels: ['good', 'scratch'] }],
    ]);
    expect(r.preview?.details.version).toBe('1.0.0');
    expect(backend.callsTo('createResource')).toHaveLength(0);
    backend.resourceSavePath = 'C:/work/models/1.0.0/part.ovmodel.json';
    const info = await r.create();
    expect(backend.callsTo('pickResourceSavePath')[0]).toEqual(['part.ovmodel.json', '.ovmodel.json']);
    expect(info?.files[0]).toBe('C:/work/models/1.0.0/part.ovmodel.json');
    await r.useCreated();
    expect(backend.callsTo('referenceResource')).toEqual([['C:/work/models/1.0.0/part.ovmodel.json']]);
    expect(backend.callsTo('resourceUses').length).toBeGreaterThan(0);
  });

  it('shows the backend refusal of invalid options as the error', async () => {
    const { model } = await setUp();
    const r = model.resources;
    r.choose('openvision.model');
    await r.pickSource();
    r.setField('id', 'Not An Id');
    r.setField('version', '1');
    expect(await r.runPreview()).toBe(false);
    expect(model.error?.diagnostics[0]?.code).toBe('invalid-model-id');
    expect(r.preview).toBeNull();
  });

  it('edits the options as JSON and back, keeping them', async () => {
    const { model } = await setUp();
    const r = model.resources;
    r.choose('openvision.model');
    r.setField('id', 'acme.part');
    r.setField('labels', 'a\nb');
    r.setRaw(true);
    expect(JSON.parse(r.rawText)).toEqual({ id: 'acme.part', labels: ['a', 'b'] });
    r.rawText = '{"id": "acme.other", "version": "2", "labels": ["c"]}';
    r.setRaw(false);
    expect(r.text).toMatchObject({ id: 'acme.other', version: '2', labels: 'c' });
    r.setRaw(true);
    r.rawText = '{ not json';
    r.setRaw(false);
    expect(r.raw).toBe(true);
    expect(r.optionsError).toMatch(/the JSON text/);
  });

  it('fills the form from a preset, keeping what the person typed, every value editable', async () => {
    const { backend, model } = await setUp();
    const r = model.resources;
    r.choose('openvision.model');
    await r.pickSource();
    r.setField('id', 'acme.part');
    r.setField('version', '1.0.0');
    expect(r.presets.map((p) => p.id)).toEqual(['caffe']);
    expect(r.applyPreset('caffe')).toBe(true);
    expect(r.text).toMatchObject({ id: 'acme.part', task: 'classification', 'preprocessing.input': 'data_0', 'preprocessing.mean': '104, 117, 123', 'preprocessing.resize.mode': 'stretch' });
    r.setField('preprocessing.mean', '103.9, 116.8, 123.7');
    expect(await r.runPreview()).toBe(true);
    expect(backend.callsTo('previewResource')[0]![2]).toEqual({
      id: 'acme.part',
      version: '1.0.0',
      task: 'classification',
      preprocessing: { input: 'data_0', mean: [103.9, 116.8, 123.7], resize: { mode: 'stretch', width: 224 } },
    });
    expect(r.applyPreset('unknown')).toBe(false);
  });

  it('writes the starter workflow of the created resource and opens it, asking before replacing one', async () => {
    const { backend, model } = await setUp();
    const r = model.resources;
    r.choose('openvision.model');
    await r.pickSource();
    r.setField('id', 'acme.part');
    r.setField('version', '1.0.0');
    backend.resourceSavePath = 'C:/work/models/1.0.0/part.ovmodel.json';
    await r.create();
    backend.savePath = 'C:/work/try_part.ovflow.json';
    expect(await r.createStarter()).toBe('C:/work/try_part.ovflow.json');
    expect(backend.callsTo('pickSavePath').at(-1)).toEqual(['try_part.ovflow.json']);
    expect(backend.callsTo('createStarter')).toEqual([['C:/work/models/1.0.0/part.ovmodel.json', 'C:/work/try_part.ovflow.json', false]]);
    expect(backend.callsTo('openDocument').at(-1)).toEqual(['C:/work/try_part.ovflow.json']);
    backend.confirmAnswer = false;
    expect(await r.createStarter()).toBeNull();
    expect(backend.callsTo('createStarter').map((c) => c[2])).toEqual([false, false]);
  });

  it('asks before replacing existing files', async () => {
    const { backend, model } = await setUp();
    const r = model.resources;
    r.choose('example.tolerance');
    await r.pickSource();
    backend.existingFiles.add('C:/work/bracket.ovpattern.json');
    backend.confirmAnswer = false;
    expect(await r.create()).toBeNull();
    expect(backend.callsTo('createResource').map((c) => c[3])).toEqual([false]);
    backend.confirmAnswer = true;
    expect(await r.create()).not.toBeNull();
    expect(backend.callsTo('createResource').map((c) => c[3])).toEqual([false, false, true]);
  });

  it('replaces the file a node reads with the backend commands, unscoped, as one change', async () => {
    const { backend, model } = await setUp();
    backend.resourcePath = 'C:/work/models/2.0.0/part.ovmodel.json';
    expect(await model.resources.replace(use({ subgraph: 'inspect' }))).toBe(true);
    expect(backend.callsTo('pickResourcePath')[0]).toEqual([['.ovmodel.json']]);
    expect(backend.callsTo('replaceResource')).toEqual([['inspect', 'model', 'C:/work/models/2.0.0/part.ovmodel.json']]);
    const batch = backend.callsTo('applyEdits')[0]![0] as { op: string }[];
    expect(batch.map((c) => c.op)).toEqual(['set_binding']);
  });
});

describe('the resources panel', () => {
  it('shows each reference with its status: verified, missing, or another version than pinned', async () => {
    const { backend, model } = await setUp();
    const info = backend.resourceInfo('models/1.0.0/part.ovmodel.json');
    backend.uses = [
      use({ node: 'good', info, pins: [{ port: 'version', pinned: '1.0.0', actual: '1.0.0', matches: true }] }),
      use({ node: 'gone', error: { code: 'resource-not-found', message: 'cannot read' } }),
      use({ node: 'moved', info, pins: [{ port: 'version', pinned: '1.0.0', actual: '2.0.0', matches: false }] }),
    ];
    model.bottomTab = 'resources';
    render(BottomPanel, { model });
    await waitFor(() => expect(screen.getByTestId('resource-use-good-status').textContent).toBe('verified'));
    expect(screen.getByTestId('resource-use-gone-status').textContent).toBe('resource-not-found');
    expect(screen.getByTestId('resource-use-moved-status').textContent).toBe('other version');
    expect(screen.getByTestId('resource-use-moved-status').getAttribute('title')).toContain('the file holds 2.0.0');
    expect(screen.getByTestId('resource-use-good-version').textContent).toBe('1.0.0');
  });

  it('shows one thing at a time: a file of the project, what it holds, and what differs in another', async () => {
    const { backend, model } = await setUp();
    const path = 'models/part.ovmodel.json';
    const entry = (path: string, name: string) => ({ path, name, category: 'resource', format: backend.resourceInfo(path).format.format, bytes: 1, references: [] });
    backend.files.project = { root: 'C:/work', total: 2, entries: [entry(path, 'Part 1'), entry('models/part2.ovmodel.json', 'Part 2')], problems: 0, counts: {} } as never;
    backend.files.compare_resources = { before: backend.resourceInfo(path), after: backend.resourceInfo('b'), differences: [{ what: 'plus', before: '10', after: '12', meaning: 'accepts more' }], by_format: true };
    model.bench.project.folder = 'C:/work';
    await model.bench.project.load();
    model.bottomTab = 'resources';
    render(BottomPanel, { model });
    // The form to make one is there until something is looked at.
    const form = (await screen.findByTestId('resource-create-format')).closest('section')!;
    expect(form.classList.contains('hidden')).toBe(false);
    await fireEvent.click(await screen.findByTestId(`resource-file-${path}`));
    await waitFor(() => expect(backend.callsTo('inspectResource').at(-1)).toEqual([`C:/work/${path}`]));
    await waitFor(() => expect(form.classList.contains('hidden')).toBe(true));
    await fireEvent.change(screen.getByTestId('resource-compare'), { target: { value: 'C:/work/models/part2.ovmodel.json' } });
    await waitFor(() => expect(screen.getByTestId('resource-differences').textContent).toContain('accepts more'));
    expect(backend.callsTo('workbench').at(-1)).toEqual([{ op: 'compare_resources', before: model.resources.shown!.files[0], after: 'C:/work/models/part2.ovmodel.json' }]);
    await fireEvent.click(screen.getByTestId('resources-new'));
    expect(form.classList.contains('hidden')).toBe(false);
  });

  it('gives what a format says as an object a part of its own', async () => {
    const summary = { details: { version: '1', preprocessing: '{"input":"data_0","mean":[1,2],"resize":{"mode":"stretch"}}' }, tables: [] };
    render(ResourceSummaryView, { summary });
    expect(screen.getByTestId('resource-summary-detail-preprocessing').textContent).toContain('input data_0, mean 1, 2');
    const part = screen.getByTestId('resource-summary-object-preprocessing');
    expect(part.classList.contains('hidden')).toBe(true);
    await fireEvent.click(screen.getByTestId('resource-summary-part-preprocessing'));
    expect(part.classList.contains('hidden')).toBe(false);
    expect(part.textContent?.replace(/\s+/g, ' ')).toContain('resize mode stretch');
  });

  it('builds the creation form from the schema and previews the summary tables', async () => {
    const { model } = await setUp();
    model.bottomTab = 'resources';
    render(BottomPanel, { model });
    await fireEvent.change(await screen.findByTestId('resource-create-format'), { target: { value: 'openvision.model' } });
    expect(screen.getByTestId('resource-option-task').tagName).toBe('SELECT');
    expect(screen.getByTestId('resource-option-labels').tagName).toBe('TEXTAREA');
    await fireEvent.click(screen.getByTestId('resource-create-source'));
    await fireEvent.input(screen.getByTestId('resource-option-id'), { target: { value: 'acme.part' } });
    await fireEvent.input(screen.getByTestId('resource-option-version'), { target: { value: '1.0.0' } });
    await fireEvent.click(screen.getByTestId('resource-create-preview'));
    await waitFor(() => expect(screen.getByTestId('resource-preview-detail-version').textContent).toBe('1.0.0'));
    expect(screen.getByTestId('resource-preview-table-Inputs').textContent).toContain('[batch × 3]');
  });
});
