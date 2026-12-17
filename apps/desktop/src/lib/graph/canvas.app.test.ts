// The canvas from the person's side: another version drawn under the graph
// (E23), a node folded from the node itself (P73), and the node of a problem
// brought into view (E43).
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';

async function shown() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  render(App, { model });
  await tick();
  return { backend, model };
}

describe('the canvas', () => {
  it('draws the compared version under the graph: what it alone has, and what differs here', async () => {
    const { model } = await shown();
    expect(screen.queryByTestId('compared-layer')).toBeNull();
    model.differences = fixtures.documentChanges();
    await waitFor(() => screen.getByTestId('removed-node-invert'));
    expect(screen.getByTestId('removed-node-invert').getAttribute('aria-label')).toBe('Removed node invert (Invert)');
    expect(screen.getByTestId('removed-node-invert').style.left).toBe('560px');
    // Both connections the removed node had: from gray, and on to threshold.
    expect(screen.getByTestId('removed-wire-invert:image')).toBeTruthy();
    expect(screen.getByTestId('removed-wire-threshold:image')).toBeTruthy();
    expect(screen.getByTestId('node-threshold').dataset.differs).toBe('changed');
    expect(screen.getByTestId('node-gray').dataset.differs).toBe('none');
    model.differences = null;
    await waitFor(() => expect(screen.queryByTestId('removed-node-invert')).toBeNull());
    expect(screen.getByTestId('node-threshold').dataset.differs).toBe('none');
  });

  it('folds a node from the node itself, as one change of the layout', async () => {
    const { backend, model } = await shown();
    const revision = model.doc!.revision;
    await fireEvent.click(screen.getByTestId('fold-threshold'));
    await waitFor(() => expect(backend.callsTo('updateLayout')).toEqual([[{ op: 'set_collapsed', node: 'threshold', collapsed: true }]]));
    expect(backend.callsTo('applyEdit')).toEqual([]);
    expect(model.doc!.revision).toBe(revision);
  });

  it('brings the node of a problem or of a failed run into view, not only chooses it', async () => {
    const { model } = await shown();
    model.focusIn(null, 'threshold');
    expect(model.selection).toEqual(['threshold']);
    expect(model.sought).toBe('threshold');
    // The canvas that shows the node takes it.
    await waitFor(() => expect(model.sought).toBeNull());
    model.showRun([], 'count');
    expect(model.sought).toBe('count');
    await waitFor(() => expect(model.sought).toBeNull());
  });
});
