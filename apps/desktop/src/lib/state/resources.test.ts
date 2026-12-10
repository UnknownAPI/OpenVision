// Saving a value as resource files and using a saved file (ADR 0042): the
// model's part, against the fake backend. Nothing here knows pattern
// models: the format comes from the catalog and the backend.
import { describe, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';

async function setUp() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  return { backend, model };
}

describe('resource files', () => {
  it('lists the suffixes of registered formats that have a loader', async () => {
    const { model } = await setUp();
    expect(model.resourceSuffixes).toContain('.ovpattern.json');
  });

  it('saves an output where the person picks, and records what was saved', async () => {
    const { backend, model } = await setUp();
    const info = await model.exportOutput('train', 'model', '.ovpattern.json');
    expect(backend.callsTo('pickResourceSavePath')[0]).toEqual(['train.ovpattern.json', '.ovpattern.json']);
    expect(backend.callsTo('exportOutput')).toEqual([['train', 'model', 'C:/work/bracket.ovpattern.json', false]]);
    expect(info?.summary.checksum).toBe('925fccbb83c882f6');
    expect(model.resource).toMatchObject({ action: 'saved', node: 'train', port: 'model' });
    expect(model.error).toBeNull();
  });

  it('asks before replacing files, and replaces them only on yes', async () => {
    const { backend, model } = await setUp();
    backend.existingFiles.add('C:/work/bracket.ovpattern.json');
    backend.confirmAnswer = false;
    expect(await model.exportOutput('train', 'model', '.ovpattern.json')).toBeNull();
    expect(backend.callsTo('confirm')).toHaveLength(1);
    expect(backend.callsTo('exportOutput').map((c) => c[3])).toEqual([false]);
    backend.confirmAnswer = true;
    expect(await model.exportOutput('train', 'model', '.ovpattern.json')).not.toBeNull();
    expect(backend.callsTo('exportOutput').map((c) => c[3])).toEqual([false, false, true]);
  });

  it('does nothing when the dialog is cancelled', async () => {
    const { backend, model } = await setUp();
    backend.resourceSavePath = null;
    expect(await model.exportOutput('train', 'model', '.ovpattern.json')).toBeNull();
    expect(backend.callsTo('exportOutput')).toHaveLength(0);
  });

  it('references a saved file by applying the backend commands as one change', async () => {
    const { backend, model } = await setUp();
    const node = await model.useResourceFile();
    expect(node).toBe('bracket_model');
    expect(backend.callsTo('pickResourcePath')[0]![0]).toContain('.ovpattern.json');
    expect(backend.callsTo('referenceResource')).toEqual([['C:/work/bracket.ovpattern.json']]);
    const batches = backend.callsTo('applyEdits');
    expect(batches).toHaveLength(1);
    expect((batches[0]![0] as { op: string }[]).map((c) => c.op)).toEqual(['add_node', 'set_binding']);
    expect(model.selection).toEqual(['bracket_model']);
    expect(model.resource).toMatchObject({ action: 'referenced', node: 'bracket_model' });
  });

  it('changes nothing when the file is refused', async () => {
    const { backend, model } = await setUp();
    backend.failures.set('referenceResource', {
      kind: 'resource',
      message: 'the checksum differs',
      diagnostics: [{ severity: 'error', code: 'checksum-mismatch', message: 'x', location: { kind: 'workflow' } }],
    });
    expect(await model.useResourceFile()).toBeNull();
    expect(backend.callsTo('applyEdits')).toHaveLength(0);
    expect(model.error?.diagnostics[0]?.code).toBe('checksum-mismatch');
  });
});
