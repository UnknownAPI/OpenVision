// Variables in the editor: declared in the workflow panel, bound in the
// inspector, shown on the canvas. The document is a fixture produced by the
// real backend from a workflow with a variable of every scope.

import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { beforeAll, describe, expect, it } from 'vitest';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { projectGraph } from '$lib/graph/projection';
import { AppModel } from '$lib/state/app.svelte';
import editCommands from '../../test/fixtures/edit-commands.json';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import BottomPanel from './BottomPanel.svelte';
import Inspector from './Inspector.svelte';
import WorkflowPanel from './WorkflowPanel.svelte';

beforeAll(registerBuiltins);

async function ready() {
  const backend = new FakeBackend();
  backend.doc = fixtures.variablesDocument();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

const lastEdit = (backend: FakeBackend) => backend.callsTo('applyEdit').at(-1)?.[0];

describe('variables in the workflow panel', () => {
  it('shows every declaration with its scope, type and value', async () => {
    const { model } = await ready();
    render(WorkflowPanel, { model });

    const nominal = screen.getByTestId('variable-nominal');
    expect((within(nominal).getByLabelText('Name of variable nominal') as HTMLInputElement).value).toBe('Nominal');
    expect((within(nominal).getByLabelText('Scope of nominal') as HTMLSelectElement).value).toBe('constant');
    expect((within(nominal).getByLabelText('Type of nominal') as HTMLSelectElement).value).toBe('core.float');
    expect((within(nominal).getByLabelText('Value of nominal') as HTMLInputElement).value).toBe('10');

    // A configuration variable has a default in the workflow and a run
    // value in the layout.
    const tolerance = screen.getByTestId('variable-tolerance');
    expect((within(tolerance).getByLabelText('Default of tolerance') as HTMLInputElement).value).toBe('0.5');
    expect((within(tolerance).getByLabelText('Run value of tolerance') as HTMLInputElement).value).toBe('0.1');

    // An execution variable has a source instead of a value.
    const upper = screen.getByTestId('variable-upper');
    expect((within(upper).getByLabelText('Source of upper') as HTMLSelectElement).value).toBe('connection:sum:result');
    expect(within(upper).queryByLabelText('Value of upper')).toBeNull();
  });

  it('shows the compiler diagnostics of a declaration at the variable', async () => {
    const { model } = await ready();
    render(WorkflowPanel, { model });
    const problem = within(screen.getByTestId('variable-pending')).getByTestId('variable-problem');
    expect(problem.textContent).toContain('an execution variable needs a source');
    expect(problem.textContent).toContain('invalid-variable');
    expect(within(screen.getByTestId('variable-nominal')).queryByTestId('variable-problem')).toBeNull();
  });

  it('renames a variable without touching its identifier', async () => {
    const { model, backend } = await ready();
    render(WorkflowPanel, { model });
    const name = screen.getByLabelText('Name of variable tolerance');
    await fireEvent.change(name, { target: { value: 'Allowed deviation' } });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'tolerance',
      variable: { name: 'Allowed deviation', type: 'core.float', scope: 'configuration', value: 0.5 },
    });
  });

  it('keeps a declaration consistent with its scope when the scope changes', async () => {
    const { model, backend } = await ready();
    render(WorkflowPanel, { model });

    // A value has no place in an execution variable.
    await fireEvent.change(screen.getByLabelText('Scope of tolerance'), { target: { value: 'execution' } });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'tolerance',
      variable: { name: 'Tolerance', type: 'core.float', scope: 'execution' },
    });

    // A source has no place in a constant, which needs a value instead.
    await fireEvent.change(screen.getByLabelText('Scope of upper'), { target: { value: 'constant' } });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(2));
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'upper',
      variable: { type: 'core.float', scope: 'constant', value: 0 },
    });
  });

  it('edits values in the workflow and run values in the layout', async () => {
    const { model, backend } = await ready();
    render(WorkflowPanel, { model });

    const value = screen.getByLabelText('Default of tolerance');
    await fireEvent.input(value, { target: { value: '0.75' } });
    await fireEvent.blur(value);
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'tolerance',
      variable: { name: 'Tolerance', type: 'core.float', scope: 'configuration', value: 0.75 },
    });

    const run = screen.getByLabelText('Run value of tolerance');
    await fireEvent.input(run, { target: { value: '2' } });
    await fireEvent.blur(run);
    await waitFor(() => expect(backend.callsTo('updateLayout')).toHaveLength(1));
    expect(backend.callsTo('updateLayout')[0]?.[0]).toEqual({ op: 'set_run_variable', id: 'tolerance', value: 2 });
    expect(backend.callsTo('applyEdit')).toHaveLength(1);

    await fireEvent.click(within(screen.getByTestId('variable-tolerance')).getByText('reset'));
    await waitFor(() => expect(backend.callsTo('updateLayout')).toHaveLength(2));
    expect(backend.callsTo('updateLayout')[1]?.[0]).toEqual({ op: 'set_run_variable', id: 'tolerance', value: null });
  });

  it('offers node outputs, workflow inputs and other variables as a source', async () => {
    const { model, backend } = await ready();
    render(WorkflowPanel, { model });
    const source = screen.getByLabelText('Source of pending') as HTMLSelectElement;
    const keys = [...source.options].map((option) => option.value);
    expect(keys).toContain('connection:check:result');
    expect(keys).toContain('variable:nominal');
    // A variable is never offered as its own source.
    expect(keys).not.toContain('variable:pending');

    await fireEvent.change(source, { target: { value: 'connection:sum:result' } });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'pending',
      variable: { type: 'core.int', scope: 'execution', source: { connection: { node: 'sum', port: 'result' } } },
    });
  });

  it('adds and removes variables with the commands the backend expects', async () => {
    const { model, backend } = await ready();
    render(WorkflowPanel, { model });
    await fireEvent.input(screen.getByLabelText('New variable id'), { target: { value: 'limit' } });
    await fireEvent.change(screen.getByLabelText('New variable scope'), { target: { value: 'configuration' } });
    await fireEvent.click(screen.getByLabelText('Add variable'));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'limit',
      variable: { type: 'core.float', scope: 'configuration' },
    });

    await fireEvent.click(screen.getByLabelText('Remove variable tolerance'));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(2));
    // The same JSON the Rust side deserialises in frontend_fixtures.rs.
    expect(lastEdit(backend)).toEqual(editCommands.find((command) => command.op === 'remove_variable'));
  });
});

describe('variable bindings', () => {
  it('are projected with the display name, keeping the identifier', async () => {
    const backend = new FakeBackend();
    const doc = fixtures.variablesDocument();
    const definitions = new Map(backend.catalog.nodes.map((node) => [node.definition.id, node]));
    const sum = projectGraph(doc, definitions, null).nodes.find((node) => node.id === 'sum')?.data;
    expect(sum?.inputs.map((row) => [row.kind, row.detail, row.variable])).toEqual([
      ['variable', 'Nominal', 'nominal'],
      ['variable', 'Tolerance', 'tolerance'],
    ]);
    // A variable binding is not a connection: it draws no edge.
    expect(projectGraph(doc, definitions, null).edges).toEqual([]);

    // Without a display name the identifier is shown.
    const check = projectGraph(doc, definitions, null).nodes.find((node) => node.id === 'check')?.data;
    expect(check?.inputs[1]).toMatchObject({ kind: 'variable', detail: 'upper', variable: 'upper' });
  });

  it('are chosen in the inspector by identifier', async () => {
    const { model, backend } = await ready();
    render(Inspector, { model });
    model.focusNode('sum');
    const row = await screen.findByTestId('inspector-input-b');
    expect((within(row).getByLabelText('Source of B') as HTMLSelectElement).value).toBe('variable');
    const choice = within(row).getByLabelText('Variable for B') as HTMLSelectElement;
    expect(choice.value).toBe('tolerance');
    // Every variable is offered with its type; the backend judges the fit.
    expect([...choice.options].map((option) => option.textContent?.trim())).toEqual([
      'Nominal · Float',
      'pending · Integer',
      'Tolerance · Float',
      'upper · Float',
    ]);

    await fireEvent.change(choice, { target: { value: 'upper' } });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toEqual({ op: 'set_binding', node: 'sum', port: 'b', binding: { variable: 'upper' } });
  });

  it('can replace a constant', async () => {
    const { model, backend } = await ready();
    render(Inspector, { model });
    model.focusNode('check');
    const row = await screen.findByTestId('inspector-input-a');
    await fireEvent.change(within(row).getByLabelText('Source of A'), { target: { value: 'variable' } });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(lastEdit(backend)).toMatchObject({ op: 'set_binding', node: 'check', port: 'a', binding: { variable: 'nominal' } });
  });
});

describe('variable problems', () => {
  it('are listed with the variable they belong to', async () => {
    const { model } = await ready();
    render(BottomPanel, { model });
    const text = screen.getByTestId('problems').textContent ?? '';
    expect(text).toContain('invalid-variable');
    expect(text).toContain('variable pending');
  });
});
