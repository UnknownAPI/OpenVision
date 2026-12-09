// A file changed by another program (`ov patch`, an editor, a checkout)
// while the document is open. The backend decides whether the file
// changed; the window asks it on focus and before saving, and never
// overwrites the file without the person's decision.

import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { AppModel } from './app.svelte';

async function ready() {
  const backend = new FakeBackend();
  backend.doc = { ...fixtures.document(), path: 'C:/work/foreground_ratio.ovflow.json' };
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('a file changed by another program', () => {
  it('is reloaded on focus when the window has no unsaved changes', async () => {
    const { model, backend } = await ready();
    backend.disk = { status: 'modified', actual: 'fnv1a64:0000000000000001' };
    const theirs = fixtures.document();
    theirs.workflow.description = 'patched by ov';
    backend.onDisk = theirs;
    await model.checkDisk();
    expect(backend.callsTo('reloadDocument')).toHaveLength(1);
    expect(model.doc?.workflow.description).toBe('patched by ov');
    expect(model.doc?.can_undo).toBe(true);
    expect(model.diskConflict).toBe(false);
    expect(model.notice).toContain('reloaded');
  });

  it('is never reloaded over unsaved changes: the person is asked', async () => {
    const { model, backend } = await ready();
    await model.edit({ op: 'set_metadata', name: 'mine', description: '' });
    backend.disk = { status: 'modified', actual: 'fnv1a64:0000000000000001' };
    await model.checkDisk();
    expect(backend.callsTo('reloadDocument')).toHaveLength(0);
    expect(model.diskConflict).toBe(true);

    render(App, { model });
    expect(screen.getByTestId('disk-conflict').textContent).toContain('changed by another program');
    await fireEvent.click(screen.getByTestId('disk-reload'));
    expect(backend.callsTo('reloadDocument')).toHaveLength(1);
    expect(model.diskConflict).toBe(false);
  });

  it('refuses an ordinary save and overwrites only when told to', async () => {
    const { model, backend } = await ready();
    await model.edit({ op: 'set_metadata', name: 'mine', description: '' });
    backend.disk = { status: 'modified', actual: 'fnv1a64:0000000000000001' };
    await model.save();
    expect(model.error?.kind).toBe('externally_modified');
    expect(model.diskConflict).toBe(true);
    expect(model.doc?.dirty).toBe(true);

    render(App, { model });
    await fireEvent.click(screen.getByTestId('disk-overwrite'));
    expect(backend.callsTo('saveDocument')).toEqual([[null], [null, true]]);
    expect(model.doc?.dirty).toBe(false);
    expect(model.diskConflict).toBe(false);
  });

  it('can be set aside; the next save asks again', async () => {
    const { model, backend } = await ready();
    await model.edit({ op: 'set_metadata', name: 'mine', description: '' });
    backend.disk = { status: 'modified', actual: 'fnv1a64:0000000000000001' };
    await model.checkDisk();
    model.dismissDiskConflict();
    expect(model.diskConflict).toBe(false);
    await model.save();
    expect(model.diskConflict).toBe(true);
  });

  it('asks nothing for a document without a file', async () => {
    const backend = new FakeBackend();
    backend.doc = fixtures.emptyDocument();
    const model = new AppModel(backend);
    await model.init();
    await model.checkDisk();
    expect(backend.callsTo('diskStatus')).toHaveLength(0);
  });
});
