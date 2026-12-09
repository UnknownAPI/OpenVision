// Changing the branches, cases and order of an existing node from the
// inspector. What may be changed comes from the backend (`body_choices`,
// generated fixtures); every change is sent as `set_body` / `set_order`.

import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeAll, describe, expect, it } from 'vitest';
import type { DocumentState } from '$lib/bindings/DocumentState';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import Inspector from './Inspector.svelte';

beforeAll(registerBuiltins);

async function ready(doc: DocumentState = fixtures.branchesDocument()) {
  const backend = new FakeBackend();
  backend.doc = doc;
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('subgraphs of an existing operation', () => {
  it('lists each role with its subgraph and changes one with set_body', async () => {
    const { model, backend } = await ready();
    model.focusNode('safe');
    render(Inspector, { model });
    expect(screen.getByTestId('body-0').textContent).toContain('then');
    const select = screen.getByTestId('body-select-1') as HTMLSelectElement;
    expect(select.value).toBe('multiply');
    // `then` is required: only `else` can be left empty.
    expect(screen.queryByTestId('body-remove-0')).toBeNull();
    expect(screen.getByTestId('body-remove-1')).toBeTruthy();

    await fireEvent.change(select, { target: { value: 'divide' } });
    expect(backend.callsTo('applyEdits').at(-1)?.[0]).toEqual([
      { op: 'set_body', node: 'safe', role: 'else', subgraph: 'divide' },
    ]);
    await fireEvent.click(screen.getByTestId('body-remove-1'));
    expect(backend.callsTo('applyEdit').at(-1)?.[0]).toEqual({
      op: 'set_body',
      node: 'safe',
      role: 'else',
      subgraph: null,
    });
  });

  it('creates the subgraph and runs it in one change', async () => {
    const { model, backend } = await ready();
    model.focusNode('safe');
    render(Inspector, { model });
    await fireEvent.change(screen.getByTestId('body-select-0'), { target: { value: '\u0000new' } });
    expect(backend.callsTo('applyEdits').at(-1)?.[0]).toEqual([
      { op: 'set_subgraph', id: 'safe_then', name: '', description: '' },
      { op: 'set_body', node: 'safe', role: 'then', subgraph: 'safe_then' },
    ]);
  });

  it('offers an unused optional role', async () => {
    const doc = fixtures.branchesDocument();
    doc.body_choices['safe'] = { unused: ['else'], removable: [], case_type: null };
    doc.bodies['safe'] = doc.bodies['safe']!.slice(0, 1);
    const { model, backend } = await ready(doc);
    model.focusNode('safe');
    render(Inspector, { model });
    await fireEvent.click(screen.getByTestId('body-add-else'));
    expect(backend.callsTo('applyEdits').at(-1)?.[0]).toEqual([
      { op: 'set_subgraph', id: 'safe_else', name: '', description: '' },
      { op: 'set_body', node: 'safe', role: 'else', subgraph: 'safe_else' },
    ]);
  });

  it('removes and adds cases of a match by their value', async () => {
    const { model, backend } = await ready();
    model.focusNode('by_mode');
    render(Inspector, { model });
    // The case and the default can both be removed.
    await fireEvent.click(screen.getByTestId('body-remove-0'));
    expect(backend.callsTo('applyEdit').at(-1)?.[0]).toEqual({
      op: 'set_body',
      node: 'by_mode',
      role: { case: 'binary' },
      subgraph: null,
    });

    // The new case's value is edited with the editor of the matched type.
    const picker = screen.getByLabelText('Value of the new case') as HTMLSelectElement;
    await fireEvent.change(picker, { target: { value: 'binary_inverse' } });
    await fireEvent.click(screen.getByTestId('case-add-button'));
    expect(backend.callsTo('applyEdits').at(-1)?.[0]).toEqual([
      { op: 'set_subgraph', id: 'by_mode_binary_inverse', name: '', description: '' },
      { op: 'set_body', node: 'by_mode', role: { case: 'binary_inverse' }, subgraph: 'by_mode_binary_inverse' },
    ]);
  });

  it('shows nothing of the kind for a registered node', async () => {
    const { model } = await ready(fixtures.document());
    model.focusNode(Object.keys(model.doc!.workflow.nodes)[0]!);
    render(Inspector, { model });
    expect(screen.queryByTestId('inspector-bodies')).toBeNull();
    expect(screen.getByTestId('inspector-order')).toBeTruthy();
  });
});

describe('explicit execution order', () => {
  it('adds and removes a node the selected one runs after', async () => {
    const { model, backend } = await ready();
    model.focusNode('safe');
    render(Inspector, { model });
    const add = screen.getByTestId('order-add') as HTMLSelectElement;
    await fireEvent.change(add, { target: { value: 'by_mode' } });
    expect(backend.callsTo('applyEdit').at(-1)?.[0]).toEqual({ op: 'set_order', node: 'safe', after: ['by_mode'] });
  });

  it('shows the order the document states and removes an entry', async () => {
    const doc = fixtures.branchesDocument();
    doc.workflow.nodes['safe']!.after = ['by_mode'];
    const { model, backend } = await ready(doc);
    model.focusNode('safe');
    render(Inspector, { model });
    expect(screen.getByTestId('order-by_mode')).toBeTruthy();
    await fireEvent.click(screen.getByTestId('order-remove-by_mode'));
    expect(backend.callsTo('applyEdit').at(-1)?.[0]).toEqual({ op: 'set_order', node: 'safe', after: [] });
  });
});
