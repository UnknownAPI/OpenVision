// What differs from the saved file: said by the session, led to and taken back
// from the panel of the workflow. The answers are those of the real session.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import type { DocumentChange } from '$lib/bindings/DocumentChange';
import { sides } from '$lib/changes';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import WorkflowPanel from './WorkflowPanel.svelte';

async function opened(dirty = true) {
  const backend = new FakeBackend();
  backend.doc = { ...fixtures.document(), dirty };
  backend.differs = fixtures.documentChanges();
  const model = new AppModel(backend);
  await model.init();
  render(WorkflowPanel, { model });
  return { model, backend };
}
const unfold = async () => {
  const part = screen.getByTestId<HTMLDetailsElement>('changes');
  part.open = true;
  await fireEvent(part, new Event('toggle'));
  await waitFor(() => screen.getAllByTestId('change'));
};

describe('what differs', () => {
  it('is asked for only while it is looked at, and again after a change', async () => {
    const { model, backend } = await opened();
    expect(backend.callsTo('documentChanges')).toHaveLength(0);
    await unfold();
    expect(screen.getByTestId('changes-count').textContent).toBe('4');
    const before = backend.callsTo('documentChanges').length;
    await model.edit({ op: 'set_metadata', name: 'x', description: '' });
    await waitFor(() => expect(backend.callsTo('documentChanges')).toHaveLength(before + 1));
  });

  it('is not there for a saved workflow', async () => {
    await opened(false);
    expect(screen.queryByTestId('changes')).toBeNull();
  });

  it('says both sides, leads to the node and selects what may change', async () => {
    const { model } = await opened();
    await unfold();
    const marked = () => model.graph.nodes.filter((n) => n.data.differs).map((n) => [n.id, n.data.differs!.how, n.data.differs!.at]);
    expect(marked()).toEqual([['compare', 'changed', ['b']], ['invert', 'changed', []], ['threshold', 'changed', ['image']]]);
    const [, input, bound] = screen.getAllByTestId('change');
    expect(input!.textContent).toMatch(/default 128\s+90/);
    expect(bound!.textContent).toMatch(/compare\.b.*input max_ratio\s+0\.5/);
    await fireEvent.click(bound!.querySelector('button')!);
    expect(model.selection).toEqual(['compare']);
    await fireEvent.click(screen.getByText('4 nodes'));
    expect(model.selection).toEqual(['compare', 'count', 'ratio', 'threshold']);
  });

  it('takes one change back with the command the session gave, also from inside a function', async () => {
    const { backend } = await opened();
    await unfold();
    await fireEvent.click(screen.getAllByTestId('change-back')[1]!);
    expect(backend.callsTo('applyEdit').at(-1)?.[0]).toEqual(fixtures.documentChanges().changes[1]!.restore);
  });

  it('compares with another file until told to stop', async () => {
    const { model, backend } = await opened(false);
    backend.pickOpenPath = () => Promise.resolve('C:/work/other.ovflow.json');
    await model.compareWith();
    await waitFor(() => expect(backend.callsTo('documentChanges').at(-1)).toEqual(['C:/work/other.ovflow.json']));
    expect(screen.getByTestId('changes').textContent).toContain('Not as in other.ovflow.json');
    await fireEvent.click(screen.getByLabelText('Stop comparing'));
    await waitFor(() => expect(screen.queryByTestId('changes')).toBeNull());
  });

  it('writes names, lists and things that were not there', () => {
    const change = (of: Partial<DocumentChange>): DocumentChange => ({ part: 'order', kind: 'changed', id: 'a', ...of });
    expect(sides(change({ before: ['x'], after: [] }))).toEqual([{ name: '', before: 'x', after: 'nothing' }]);
    expect(sides(change({ part: 'description', before: ['A', ''], after: ['B', ''] }))).toEqual([{ name: 'name', before: '"A"', after: '"B"' }]);
    expect(sides(change({ kind: 'added', after: {} }))).toEqual([]);
    expect(sides(change({ port: 'p', before: { expression: '@a + 1' }, after: { variable: 'a' } }))).toEqual([{ name: '', before: '= @a + 1', after: '@a' }]);
  });
});
