// What a change did, from the person's side: the values on the graph, the line
// below it, the list it opens, and the results from before while a key is held.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import type { LastChange } from '$lib/bindings/LastChange';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';

async function shown() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  render(App, { model });
  await tick();
  return { backend, model };
}

/** Runs, with `change` as what led to it. */
async function ran(backend: FakeBackend, model: AppModel, change: (told: LastChange) => void = () => undefined) {
  backend.onLastChange = () => {
    const told = fixtures.lastChange();
    told.revision = model.run!.revision;
    told.inputs_revision = model.run!.inputs_revision;
    change(told);
    return told;
  };
  await model.runWorkflow();
  await waitFor(() => expect(model.change.last).not.toBeNull());
  await tick();
}

const node = (id: string) => screen.getByTestId(`node-${id}`);
const result = (id: string) => node(id).dataset.result;
const line = () => screen.getByTestId('toolbar-status').textContent!.replace(/\s+/g, ' ');
const value = (id: string, port: string) => node(id).querySelector(`[data-testid="output-${port}"]`)!.textContent!.replace(/\s+/g, ' ').trim();
const key = (type: 'keyDown' | 'keyUp', init: object) => fireEvent[type](document.body, init);

describe('what the last change did', () => {
  it('stands on the graph where it is different, in both values, and nowhere else', async () => {
    const { backend, model } = await shown();
    await model.runWorkflow();
    expect(result('count')).toBe('none');
    expect(line()).toContain('Up to date');
    expect(line()).toContain('Run completed');

    await ran(backend, model);
    expect(result('count')).toBe('changed');
    expect(value('count', 'count')).toContain('0 → 12');
    expect(value('threshold', 'image')).toContain('changed');
    expect(node('threshold').querySelector('[data-testid="result-mark"]')!.textContent).toBe('Changed');
    // The same is shown by nothing.
    for (const same of ['load', 'gray', 'invert', 'compare']) expect(result(same)).toBe('none');
    expect(value('count', 'total')).not.toContain('→');
  });

  it('is said in one line, which lists it output by output', async () => {
    const { backend, model } = await shown();
    await ran(backend, model);
    expect(screen.getByTestId('line-state').textContent).toBe('Changed');
    expect(screen.getByTestId('line-what').textContent).toBe('threshold.threshold 250 → input threshold');
    expect(screen.getByTestId('line-outputs').textContent).toBe('foreground_pixels 0 px → 12 px, ratio 0 → 0.75');

    await fireEvent.click(screen.getByTestId('lower-toggle'));
    const list = await screen.findByTestId('what-changed');
    expect(model.shell.lower).toBe(false);
    expect(screen.getByTestId('output-change-ratio').textContent).toContain('0 → 0.75');
    expect(list.querySelector('details')!.open).toBe(false);
    expect(screen.getByTestId('same-outputs').textContent).toContain('1 the same');
    // The panel below is still one press away.
    await fireEvent.click(screen.getByTestId('change-lower'));
    expect(model.shell.lower).toBe(true);
    expect(screen.queryByTestId('what-changed')).toBeNull();
  });

  it('says outright when no output changed', async () => {
    const { backend, model } = await shown();
    await ran(backend, model, ({ difference }) => {
      difference.equal = ['foreground_pixels', 'pass', 'ratio'];
      difference.differing = [];
    });
    expect(screen.getByTestId('line-outputs').textContent).toBe('no output changed');
    await fireEvent.click(screen.getByTestId('lower-toggle'));
    expect((await screen.findByTestId('no-output-changed')).textContent).toBe('No output changed.');
  });

  it('is not said of another run than the one that is shown', async () => {
    const { backend, model } = await shown();
    const answers: ((change: LastChange | null) => void)[] = [];
    backend.onLastChange = () => new Promise((resolve) => answers.push(resolve));
    await model.runWorkflow();
    await waitFor(() => expect(answers).toHaveLength(1));
    const late = { ...fixtures.lastChange(), revision: model.run!.revision, inputs_revision: model.run!.inputs_revision };
    await model.runWorkflow();
    await waitFor(() => expect(answers).toHaveLength(2));
    answers[1]!(null);
    answers[0]!(late);
    await tick();
    expect(model.change.last).toBeNull();
    // Nor one that was made of another revision.
    backend.onLastChange = () => ({ ...late, revision: late.revision + 1 });
    await model.runWorkflow();
    await tick();
    expect(model.change.last).toBeNull();
  });

  it('gives way to the word that results wait, until the next run', async () => {
    const { backend, model } = await shown();
    await ran(backend, model);
    backend.onEdit = (doc) => (doc.waiting = ['compare']);
    await model.edit({ op: 'set_binding', node: 'compare', port: 'b', binding: { const: 0.1 } });
    await tick();
    expect(result('compare')).toBe('waiting');
    expect(node('compare').querySelector('[data-testid="result-mark"]')!.textContent).toBe('Waiting');
    // What the change cannot reach is as it would be.
    expect(result('count')).toBe('none');
    expect(line()).toContain('Waiting');
    expect(line()).toContain('1 node from before the change');
  });

  it('can be put away, and stays away when the same is run again', async () => {
    const { backend, model } = await shown();
    await ran(backend, model);
    await fireEvent.click(screen.getByTestId('lower-toggle'));
    await fireEvent.click(await screen.findByTestId('change-put-away'));
    expect(result('count')).toBe('none');
    await model.runWorkflow();
    await tick();
    expect(result('count')).toBe('none');
    expect(line()).toContain('Up to date');
  });

  it('says why a node did not run', async () => {
    const { backend, model } = await shown();
    backend.nextRun = fixtures.failedRun();
    await model.runWorkflow();
    await tick();
    const mark = node('gray').querySelector('[data-testid="not-run"]')!;
    expect(mark.textContent).toContain('not run');
    expect(mark.getAttribute('title')).toBe('Not run: a node it reads did not give a result');
    expect(line()).toContain('Run failed');
  });
});

describe('before', () => {
  it('shows graph and viewer as they were while B is held, and runs nothing', async () => {
    const { backend, model } = await shown();
    await ran(backend, model);
    model.imageSelection = { node: 'threshold', port: 'image' };
    const was = fixtures.lastChange().before.run.node_outputs.threshold![0]!.image!.handle;
    const calls = () => backend.callsTo('runWorkflow').length + backend.callsTo('preview').length + backend.callsTo('applyEdit').length;
    const before = calls();
    expect(await screen.findByTestId('change-before-after')).toBeTruthy();

    await key('keyDown', { key: 'b' });
    expect(line()).toContain('Before');
    expect(value('count', 'count')).not.toContain('12');
    expect(result('count')).toBe('none');
    expect(model.shownResults?.node_outputs.threshold![0]!.image!.handle).toBe(was);
    await waitFor(() => expect(backend.callsTo('fetchPreview').some(([handle]) => handle === was)).toBe(true));
    // The key repeats while it is held.
    await key('keyDown', { key: 'b', repeat: true });
    expect(model.change.before).toBe(true);

    await key('keyUp', { key: 'b' });
    expect(model.change.before).toBe(false);
    expect(value('count', 'count')).toContain('0 → 12');
    expect(calls()).toBe(before);
  });

  it('ends when the window loses the focus, and is a letter in a text field', async () => {
    const { backend, model } = await shown();
    await ran(backend, model);
    await key('keyDown', { key: 'b' });
    expect(model.change.before).toBe(true);
    await fireEvent.blur(window);
    expect(model.change.before).toBe(false);
    await fireEvent.keyDown(screen.getByTestId('find-node'), { key: 'b' });
    expect(model.change.before).toBe(false);
  });

  it('means nothing where nothing was changed', async () => {
    const { model } = await shown();
    await model.runWorkflow();
    await key('keyDown', { key: 'b' });
    expect(model.change.before).toBe(false);
    expect(screen.queryByTestId('change-before-after')).toBeNull();
  });
});

describe('a look', () => {
  it('is dashed and named, what it did not compute waits, and B shows the document', async () => {
    const { backend, model } = await shown();
    await model.runWorkflow();
    let sequence = 0;
    backend.onPreview = (request) => ({ ...fixtures.previewExact(), revision: request.revision, level: request.level, sequence: ++sequence, ...(request.level === 'approximate' ? { difference: undefined } : {}) });
    model.trying.hold(null, 'threshold', 'threshold', 250, true);
    await waitFor(() => expect(result('threshold')).toBe('approximate'));
    expect(screen.getByTestId('line-state').textContent).toBe('Approximate');
    await waitFor(() => expect(result('threshold')).toBe('preview'));
    expect(backend.callsTo('preview').map(([request]) => (request as { compare: boolean }).compare)).toEqual([false, true]);
    expect(node('threshold').querySelector('[data-testid="result-mark"]')!.textContent).toBe('Preview');
    expect([result('count'), result('ratio'), result('gray')]).toEqual(['waiting', 'waiting', 'none']);
    expect(screen.getByTestId('line-what').textContent).toBe('threshold.threshold input threshold → 250');
    expect(screen.getByTestId('line-outputs').textContent).toBe('3 outputs not computed');

    await key('keyDown', { key: 'b' });
    expect(result('threshold')).toBe('none');
    expect(model.shownResults).toBe(model.run);
    await key('keyUp', { key: 'b' });
    expect(result('threshold')).toBe('preview');

    // Given up, nothing of it is left.
    model.trying.drop();
    await tick();
    expect(result('threshold')).toBe('none');
    expect(line()).toContain('Up to date');
  });
});
