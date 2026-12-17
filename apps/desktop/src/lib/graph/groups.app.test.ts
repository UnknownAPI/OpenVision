// Visual groups from the person's side: the selection is framed with a
// label, the frame selects its nodes and can be removed. Groups are layout:
// the workflow and its revision never change.
import { fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('node groups', () => {
  it('frames the selected nodes as a labelled group without changing the workflow', async () => {
    const { model, backend } = await ready();
    render(App, { model });
    const revision = model.doc!.revision;
    model.select(['threshold', 'invert']);
    await tick();

    // With several nodes chosen the bar below the graph is what can be done with them.
    expect(screen.getByTestId('toolbar').dataset.several).toBe('true');
    await fireEvent.input(screen.getByLabelText('Group label'), { target: { value: 'Segmentation' } });
    await fireEvent.click(screen.getByTestId('group-selection'));
    await tick();

    expect(backend.callsTo('updateLayout')).toEqual([[{ op: 'set_group', id: 'g1', group: { label: 'Segmentation', nodes: ['threshold', 'invert'] } }]]);
    expect(backend.callsTo('applyEdit')).toEqual([]);
    expect(backend.callsTo('applyEdits')).toEqual([]);
    expect(model.doc!.revision).toBe(revision);
    expect(screen.getByTestId('group-g1').textContent).toContain('Segmentation');

    model.select([]);
    await fireEvent.click(screen.getByTestId('group-select-g1'));
    expect([...model.selection].sort()).toEqual(['invert', 'threshold']);

    await fireEvent.click(screen.getByLabelText('Ungroup Segmentation'));
    await tick();
    expect(backend.callsTo('updateLayout').at(-1)).toEqual([{ op: 'set_group', id: 'g1', group: null }]);
    expect(screen.queryByTestId('group-g1')).toBeNull();
  });

  it('groups inside the subgraph that is shown', async () => {
    const backend = new FakeBackend();
    backend.doc = fixtures.subgraphsDocument();
    const model = new AppModel(backend);
    await model.init();
    model.enterSubgraph('scale', null);
    model.selection = ['times'];
    expect(await model.groupSelection('')).toBe('g1');
    expect(backend.callsTo('updateLayout')).toEqual([
      [{ op: 'within', subgraph: 'scale', update: { op: 'set_group', id: 'g1', group: { label: 'Group 1', nodes: ['times'] } } }],
    ]);
    expect(model.current?.groups.g1?.label).toBe('Group 1');
  });
});

describe('canvas notes and arranging', () => {
  it('adds, edits and removes a note as layout only', async () => {
    const { model, backend } = await ready();
    render(App, { model });
    const revision = model.doc!.revision;
    await fireEvent.click(screen.getByTestId('add-comment'));
    await tick();
    const added = backend.callsTo('updateLayout')[0]![0] as { op: string; id: string };
    expect(added).toMatchObject({ op: 'set_comment', id: 'c1', comment: { text: 'Comment' } });
    const text = screen.getByTestId('comment-text-c1') as HTMLTextAreaElement;
    await fireEvent.input(text, { target: { value: 'Tuned on batch 7' } });
    await fireEvent.blur(text);
    await tick();
    expect(model.current?.comments.c1?.text).toBe('Tuned on batch 7');
    await fireEvent.click(screen.getByLabelText('Remove the comment'));
    await tick();
    expect(screen.queryByTestId('comment-c1')).toBeNull();
    expect(backend.callsTo('applyEdit')).toEqual([]);
    expect(model.doc!.revision).toBe(revision);
  });

  it('colours a group', async () => {
    const { model, backend } = await ready();
    render(App, { model });
    model.select(['threshold', 'invert']);
    await tick();
    await fireEvent.click(screen.getByTestId('group-selection'));
    await tick();
    await fireEvent.click(screen.getByTestId('group-colour-g1'));
    await tick();
    expect(backend.callsTo('updateLayout').at(-1)).toEqual([
      { op: 'set_group', id: 'g1', group: { label: 'Group 1', nodes: ['threshold', 'invert'], color: '#f59e0b' } },
    ]);
  });

  it('finds a node by title and selects it', async () => {
    const { model } = await ready();
    render(App, { model });
    await tick();
    await fireEvent.input(screen.getByTestId('find-node'), { target: { value: 'thresh' } });
    await tick();
    expect(screen.getByTestId('find-count').textContent).toBe('1');
    await fireEvent.submit(screen.getByTestId('find-node').closest('form')!);
    expect(model.selection).toEqual(['threshold']);
  });
});
