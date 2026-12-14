import { describe, expect, it, vi } from 'vitest';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { AppModel } from './app.svelte';

async function ready(backend = new FakeBackend()) {
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('AppModel', () => {
  it('loads the catalog, the document and the last run from the backend', async () => {
    const { model, backend } = await ready();
    expect(backend.calls.map(([name]) => name)).toEqual(['getCatalog', 'getDocument', 'getLastRun', 'getDataset']);
    expect(model.datasets.view).toBeNull();
    expect(model.catalog?.nodes.length).toBe(backend.catalog.nodes.length);
    expect(model.doc?.workflow.name).toBe('Dark Area Ratio');
    expect(model.definitions.get('example.image.invert')?.extension).toBe('example.imaging');
    expect(model.graph.nodes).toHaveLength(7);
    expect(model.documentEpoch).toBe(1);
  });

  it('starts a workflow from a template as a new file, suggesting a name next to it', async () => {
    const { model, backend } = await ready();
    backend.openPath = 'C:\\lib\\part_check.ovflow.json';
    backend.savePath = 'D:/work/line7.ovflow.json';
    await model.newFromTemplate();
    expect(backend.callsTo('pickSavePath')).toEqual([['part_check-copy.ovflow.json']]);
    expect(backend.callsTo('newFromTemplate')).toEqual([['C:\\lib\\part_check.ovflow.json', 'D:/work/line7.ovflow.json']]);
    expect(model.doc?.path).toBe('D:/work/line7.ovflow.json');
    // A cancelled choice of the new file creates nothing.
    backend.savePath = null;
    await model.newFromTemplate();
    expect(backend.callsTo('newFromTemplate')).toHaveLength(1);
  });

  it('sends edits as commands and replaces its document with the answer', async () => {
    const { model, backend } = await ready();
    backend.onEdit = (doc) => {
      const inputs = doc.workflow.nodes.threshold?.inputs;
      if (inputs) inputs.threshold = { const: 200 };
    };
    const command = { op: 'set_binding', node: 'threshold', port: 'threshold', binding: { const: 200 } } as const;
    const shown = model.doc!.revision;
    expect(await model.edit(command)).toBe(true);

    // With the revision of the document the edit was made on.
    expect(backend.callsTo('applyEdit')).toEqual([[command, shown]]);
    expect(model.doc).toEqual(backend.doc);
    expect(model.doc?.dirty).toBe(true);
    const row = model.graph.nodes.find((n) => n.id === 'threshold')?.data.inputs.find((p) => p.id === 'threshold');
    expect(row).toMatchObject({ kind: 'const', detail: '200' });
  });

  it('copies the selected nodes and pastes them as one change, further away each time', async () => {
    const { model, backend } = await ready();
    expect(await model.paste()).toBe(false);
    model.selection = ['threshold'];
    expect(await model.copySelection()).toBe(true);
    expect(backend.callsTo('copyNodes')).toEqual([[null, ['threshold']]]);

    const shown = model.doc!.revision;
    expect(await model.paste()).toBe(true);
    const [[, fragment, offset]] = backend.callsTo('pasteCommands') as [[unknown, unknown, unknown]];
    expect(fragment).toBe(model.clipboard);
    expect(offset).toEqual({ x: 40, y: 40 });
    // The backend's commands go unchanged, in one batch: one undo step.
    expect(backend.callsTo('applyEdits')).toEqual([[[{ op: 'insert_node', id: 'threshold_2', node: backend.copied('threshold'), position: null }], shown]]);
    expect(model.selection).toEqual(['threshold_2']);

    await model.paste();
    expect(backend.callsTo('pasteCommands')[1]?.[2]).toEqual({ x: 80, y: 80 });
  });

  it('pastes into the subgraph that is shown without wrapping the commands again', async () => {
    const { model, backend } = await ready();
    model.clipboard = { nodes: { a: backend.copied('a') }, positions: {} };
    backend.pasteCommands = async (subgraph, fragment, offset) => {
      backend.calls.push(['pasteCommands', subgraph, fragment, offset]);
      return [{ op: 'within', subgraph: 'body', command: { op: 'insert_node', id: 'a', node: backend.copied('a'), position: null } }];
    };
    model.scopePath = ['body'];
    expect(await model.paste()).toBe(true);
    expect(backend.callsTo('pasteCommands')[0]?.[0]).toBe('body');
    const [[commands]] = backend.callsTo('applyEdits') as [[{ op: string; command: { op: string } }[]]];
    expect(commands[0]).toMatchObject({ op: 'within', subgraph: 'body', command: { op: 'insert_node' } });
    expect(model.selection).toEqual(['a']);
  });

  it('keeps the document and reports the error when an edit is rejected', async () => {
    const { model, backend } = await ready();
    const before = model.doc;
    backend.failures.set('applyEdit', { kind: 'edit', message: 'node `nope` does not exist', diagnostics: [] });
    expect(await model.edit({ op: 'remove_nodes', nodes: ['nope'] })).toBe(false);
    expect(model.doc).toBe(before);
    expect(model.error?.kind).toBe('edit');
    expect(model.error?.message).toContain('nope');

    // The next successful operation clears the error.
    await model.edit({ op: 'set_metadata', name: 'x', description: '' });
    expect(model.error).toBeNull();
  });

  it('only asks for undo and redo when the backend says they are possible', async () => {
    const { model, backend } = await ready();
    await model.undo();
    await model.redo();
    expect(backend.callsTo('undo')).toHaveLength(0);
    expect(backend.callsTo('redo')).toHaveLength(0);

    backend.doc = { ...backend.doc, can_undo: true, can_redo: true };
    await model.validate();
    await model.undo();
    await model.redo();
    expect(backend.callsTo('undo')).toHaveLength(1);
    expect(backend.callsTo('redo')).toHaveLength(1);
  });

  it('validates by asking the backend and shows the problems', async () => {
    const { model, backend } = await ready();
    model.bottomTab = 'timings';
    backend.doc = fixtures.brokenDocument();
    await model.validate();
    expect(model.bottomTab).toBe('problems');
    expect(model.errorCount).toBe(4);
    expect(model.diagnostics.map((d) => d.code).sort()).toEqual(['extension-missing', 'missing-input', 'type-mismatch', 'unknown-node-type']);
  });

  it('runs the workflow and shows the results', async () => {
    const { model } = await ready();
    const pending = model.runWorkflow();
    expect(model.running).toBe(true);
    await pending;
    expect(model.running).toBe(false);
    expect(model.run?.report.status).toBe('completed');
    expect(model.bottomTab).toBe('results');
    expect(model.runIsStale).toBe(false);
    // Two runs may take the same time: they are counted.
    expect(model.runsEnded).toBe(1);
    await model.runWorkflow();
    expect(model.runsEnded).toBe(2);
  });

  it('marks results as out of date once the workflow changes', async () => {
    const { model } = await ready();
    await model.runWorkflow();
    await model.edit({ op: 'set_metadata', name: 'renamed', description: '' });
    expect(model.runIsStale).toBe(true);
    expect(model.graph.nodes.every((n) => n.data.stale)).toBe(true);
    await model.runWorkflow();
    expect(model.runIsStale).toBe(false);
  });

  it('shows the problems when the backend refuses to run', async () => {
    const { model, backend } = await ready();
    backend.failures.set('runWorkflow', {
      kind: 'invalid_workflow',
      message: 'the workflow has errors and cannot run',
      diagnostics: fixtures.brokenDocument().diagnostics,
    });
    await model.runWorkflow();
    expect(model.running).toBe(false);
    expect(model.run).toBeNull();
    expect(model.bottomTab).toBe('problems');
    expect(model.error?.diagnostics).toHaveLength(4);
  });

  it('does not start a second run while one is in progress', async () => {
    const { model, backend } = await ready();
    const first = model.runWorkflow();
    const second = model.runWorkflow();
    await Promise.all([first, second]);
    expect(backend.callsTo('runWorkflow')).toHaveLength(1);
  });

  it('keeps the selected image across runs by node and port, not by handle', async () => {
    const { model, backend } = await ready();
    await model.runWorkflow();
    model.imageSelection = { node: 'invert', port: 'image' };
    const again = fixtures.run();
    for (const outputs of Object.values(again.node_outputs)) {
      for (const output of outputs ?? []) if (output.image) output.image.handle += 100;
    }
    backend.nextRun = again;
    await model.runWorkflow();
    expect(model.imageSelection).toEqual({ node: 'invert', port: 'image' });

    backend.nextRun = fixtures.failedRun();
    await model.runWorkflow();
    expect(model.imageSelection).toBeNull();
  });

  it('opens another document and forgets what belonged to the previous one', async () => {
    const { model, backend } = await ready();
    await model.runWorkflow();
    model.select(['gray']);
    backend.doc = fixtures.brokenDocument();
    await model.open();
    expect(backend.callsTo('openDocument')).toEqual([['picked.ovflow.json']]);
    expect(model.doc?.workflow.name).toBe('Broken');
    expect(model.run).toBeNull();
    expect(model.selection).toEqual([]);
    expect(model.documentEpoch).toBe(2);
  });

  it('asks before discarding unsaved changes, and keeps them when the answer is no', async () => {
    const { model, backend } = await ready();
    await model.edit({ op: 'set_metadata', name: 'changed', description: '' });
    const asked: string[] = [];
    const answering = async (action: Promise<unknown>, what: 'save' | 'lose' | null) => {
      await vi.waitFor(() => expect(model.bench.unsaved).not.toBeNull());
      asked.push(model.bench.unsaved!.name);
      model.bench.unsaved!.answer(what);
      await action;
    };
    await answering(model.newDocument(), null);
    await answering(model.open('other.ovflow.json'), null);
    expect(asked).toHaveLength(2);
    expect(backend.callsTo('newDocument')).toHaveLength(0);
    expect(backend.callsTo('openDocument')).toHaveLength(0);

    await answering(model.newDocument(), 'lose');
    expect(backend.callsTo('newDocument')).toHaveLength(1);
    expect(Object.keys(model.doc?.workflow.nodes ?? {})).toHaveLength(0);
  });

  it('does nothing when the open dialog is cancelled', async () => {
    const { model, backend } = await ready();
    backend.openPath = null;
    await model.open();
    expect(backend.callsTo('openDocument')).toHaveLength(0);
  });

  it('saves to the current path, or asks for one when there is none', async () => {
    const { model, backend } = await ready();
    await model.save();
    expect(backend.callsTo('saveDocument')).toEqual([[null]]);
    expect(backend.callsTo('pickSavePath')).toHaveLength(0);

    backend.doc = fixtures.emptyDocument();
    await model.validate();
    await model.save();
    expect(backend.callsTo('pickSavePath')).toHaveLength(1);
    expect(backend.callsTo('saveDocument')[1]).toEqual(['saved.ovflow.json']);
    expect(model.doc?.path).toBe('saved.ovflow.json');
  });

  it('reports a failed save and stays modified', async () => {
    const { model, backend } = await ready();
    await model.edit({ op: 'set_metadata', name: 'changed', description: '' });
    backend.failures.set('saveDocument', { kind: 'workflow_file', message: 'access denied', diagnostics: [] });
    await model.save();
    expect(model.error?.kind).toBe('workflow_file');
    expect(model.doc?.dirty).toBe(true);
  });

  it('sends layout changes separately from workflow edits', async () => {
    const { model, backend } = await ready();
    await model.updateLayout({ op: 'move_nodes', positions: { gray: { x: 10, y: 20 } } });
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
    expect(backend.callsTo('updateLayout')).toHaveLength(1);
    expect(model.doc?.layout_dirty).toBe(true);
    expect(model.doc?.dirty).toBe(false);
  });

  it('a late answer about the layout never brings back the document that was open before', async () => {
    const { model, backend } = await ready();
    const before = backend.doc;
    let answer = (): void => undefined;
    const real = backend.updateLayout;
    let first = true;
    backend.updateLayout = (update) => {
      if (!first) return real(update);
      first = false;
      return new Promise((done) => (answer = () => done(before)));
    };
    const moved = model.updateLayout({ op: 'set_viewport', viewport: { x: 1, y: 2, zoom: 1 } });
    await Promise.resolve();
    const opened = model.open('other.ovflow.json');
    await new Promise((done) => setTimeout(done));
    // Asked for while the other one is being opened: it is about the one shown.
    const late = model.updateLayout({ op: 'move_nodes', positions: { gray: { x: 1, y: 1 } } });
    const edited = model.edit({ op: 'set_metadata', name: 'changed', description: '' });
    await Promise.resolve();
    backend.doc = { ...fixtures.emptyDocument(), path: 'other.ovflow.json' };
    answer();
    await Promise.all([moved, opened, late]);
    expect(await edited).toBe(false);
    expect(model.doc?.path).toBe('other.ovflow.json');
    expect(backend.callsTo('updateLayout')).toHaveLength(0);
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
  });

  it('distinguishes a selection made elsewhere from one made on the canvas', async () => {
    const { model } = await ready();
    model.select(['gray']);
    expect(model.selectionEpoch).toBe(0);
    expect(model.selectedNode).toBe('gray');
    model.focusNode('compare');
    expect(model.selectionEpoch).toBe(1);
    expect(model.selection).toEqual(['compare']);
    model.select(['compare', 'gray']);
    expect(model.selectedNode).toBeNull();
  });
});

describe('what failed', () => {
  it('is said until a person has done something else, not until the graph was moved', async () => {
    const backend = new FakeBackend();
    const model = new AppModel(backend);
    await model.init();
    backend.failures.set('undo', { kind: 'edit', message: 'this cannot be undone', diagnostics: [] });
    model.doc = { ...model.doc!, can_undo: true };
    await model.undo();
    expect(model.error?.message).toBe('this cannot be undone');
    await model.updateLayout({ op: 'set_viewport', viewport: { x: 3, y: 4, zoom: 1 } });
    await model.runWorkflow({ automatic: true });
    expect(model.error?.message).toBe('this cannot be undone');
    await model.runWorkflow();
    expect(model.error).toBeNull();
  });

  it('by itself is taken back by itself', async () => {
    const backend = new FakeBackend();
    const model = new AppModel(backend);
    await model.init();
    backend.failures.set('updateLayout', { kind: 'io', message: 'the layout was not written', diagnostics: [] });
    await model.updateLayout({ op: 'set_viewport', viewport: { x: 3, y: 4, zoom: 1 } });
    expect(model.error).not.toBeNull();
    await model.updateLayout({ op: 'set_viewport', viewport: { x: 5, y: 4, zoom: 1 } });
    expect(model.error).toBeNull();
  });
});
