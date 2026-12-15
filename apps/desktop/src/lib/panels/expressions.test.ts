// Expressions in the editor: written in the inspector or as the source of a
// variable, checked by the backend while typing, shown on the canvas. The
// document and the check results are fixtures produced by the real backend.

import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { beforeAll, describe, expect, it } from 'vitest';
import { complete, expressionFor, namesIn, quoteName, spelled, suggest, wordStart } from '$lib/expression';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { graphOf, projectGraph } from '$lib/graph/projection';
import { AppModel } from '$lib/state/app.svelte';
import editCommands from '../../test/fixtures/edit-commands.json';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import BottomPanel from './BottomPanel.svelte';
import Inspector from './Inspector.svelte';
import WorkflowPanel from '../../test/WorkflowViews.svelte';

beforeAll(registerBuiltins);

async function ready() {
  const backend = new FakeBackend();
  backend.doc = fixtures.expressionsDocument();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

const lastEdit = (backend: FakeBackend) => backend.callsTo('applyEdit').at(-1)?.[0];

function editorIn(container: HTMLElement) {
  const editor = within(container).getByTestId('expression-editor');
  return {
    editor,
    area: within(editor).getByRole('textbox') as HTMLTextAreaElement,
    type: () => within(editor).getByTestId('expression-type').textContent?.trim(),
    problems: () => within(editor).queryAllByTestId('expression-problem'),
    apply: () => within(editor).getByRole('button', { name: 'Apply' }) as HTMLButtonElement,
  };
}

async function typeInto(area: HTMLTextAreaElement, text: string) {
  area.focus();
  area.value = text;
  area.setSelectionRange(text.length, text.length);
  await fireEvent.input(area);
}

describe('spelling names', () => {
  it('quotes what is not a plain word', () => {
    expect(quoteName('nominal')).toBe('nominal');
    expect(quoteName('max-width')).toBe('`max-width`');
    expect(quoteName('raw.gain')).toBe('`raw.gain`');
    expect(quoteName('2nd')).toBe('`2nd`');
    expect(quoteName('if')).toBe('`if`');
  });

  it('turns any binding into the expression that reads the same thing', () => {
    expect(expressionFor({ variable: 'nominal' })).toBe('nominal');
    expect(expressionFor({ input: 'raw.gain' })).toBe('@`raw.gain`');
    expect(expressionFor({ connection: { node: 'stage-1', port: 'result' } })).toBe('$`stage-1`.result');
    expect(expressionFor({ const: 2.5 })).toBe('2.5');
    expect(expressionFor({ const: 'a "b"' })).toBe('"a \\"b\\""');
    expect(expressionFor({ const: true })).toBe('true');
    expect(expressionFor({ const: [1, 2] })).toBe('');
    expect(expressionFor({ expression: 'a + b' })).toBe('a + b');
    expect(expressionFor(null)).toBe('');
  });

  it('completes the word before the caret from what the workflow declares', () => {
    const doc = fixtures.expressionsDocument();
    const names = namesIn(graphOf(doc, null), fixtures.catalog());
    const inserts = (text: string) => suggest(names, text, text.length).map((s) => s.insert);

    expect(inserts('1 + nom')).toEqual(['nominal']);
    expect(inserts('@')).toEqual(['@measured']);
    expect(inserts('$ch')).toEqual(['$check.result']);
    expect(inserts('ab')).toContain('abs(');
    expect(inserts('1 + ')).toEqual([]);
    // Nothing to offer once the name is complete.
    expect(inserts('nominal')).toEqual([]);

    expect(wordStart('1 + nom', 7)).toBe(4);
    expect(complete('1 + nom * 2', 7, 'nominal')).toEqual({ text: '1 + nominal * 2', caret: 11 });
  });

  it('describes a function by its signature', () => {
    const names = namesIn(null, fixtures.catalog());
    const clamp = names.find((name) => name.insert === 'clamp(');
    expect(clamp?.detail).toBe('clamp(x: t, low: t, high: t) -> t');
    // Overloads are offered once.
    expect(names.filter((name) => name.insert === 'abs(')).toHaveLength(1);
  });
});

describe('expressions in the inspector', () => {
  it('shows a bound expression with the type the backend inferred', async () => {
    const { model, backend } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });

    const row = screen.getByTestId('inspector-input-a');
    expect((within(row).getByLabelText('Source of A') as HTMLSelectElement).value).toBe('expression');
    const { editor, area, type, problems, apply } = editorIn(row);
    expect(area.value).toBe('abs(@measured - nominal)');
    // What comes with the answer has its line before: nothing below moves then.
    const lines = editor.childElementCount;
    expect(within(editor).getByTestId('expression-about').textContent?.trim()).toBe('');
    await waitFor(() => expect(type()).toBe('Float'));
    expect(editor.childElementCount).toBe(lines);
    expect(within(row).getByTestId('expression-reads').textContent).toContain('nominal, @measured');
    expect(problems()).toHaveLength(0);
    expect(apply().disabled).toBe(true);
    expect(backend.callsTo('checkExpression')[0]).toEqual([
      null,
      { kind: 'input', node: 'check', port: 'a' },
      'abs(@measured - nominal)',
    ]);
  });

  it('checks the draft with the backend while it is typed and stores it on Apply', async () => {
    const { model, backend } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });
    const row = screen.getByTestId('inspector-input-a');
    const { area, type, problems, apply } = editorIn(row);

    await typeInto(area, 'abs(@measured - nominl)');
    await waitFor(() => expect(problems()).toHaveLength(1));
    expect(problems()[0]?.textContent).toContain('1:17');
    expect(problems()[0]?.textContent).toContain('variable `nominl` is not declared');
    expect(type()).toBe('no type');
    // Nothing was stored by typing.
    expect(backend.callsTo('applyEdit')).toHaveLength(0);

    // The problem selects the text it is about.
    await fireEvent.click(problems()[0] as HTMLElement);
    expect([area.selectionStart, area.selectionEnd]).toEqual([16, 22]);

    await typeInto(area, 'abs(@measured - nominal) * 2');
    await waitFor(() => expect(problems()).toHaveLength(0));
    expect(apply().disabled).toBe(false);
    await fireEvent.click(apply());
    expect(lastEdit(backend)).toEqual({
      op: 'set_binding',
      node: 'check',
      port: 'a',
      binding: { expression: 'abs(@measured - nominal) * 2' },
    });
  });

  it('reports a result of the wrong type without a position', async () => {
    const { model } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });
    const { area, type, problems } = editorIn(screen.getByTestId('inspector-input-a'));
    await typeInto(area, 'nominal > 1');
    await waitFor(() => expect(problems()).toHaveLength(1));
    expect(type()).toBe('Boolean');
    expect(problems()[0]?.textContent).toContain('type-mismatch');
  });

  it('applies with Ctrl+Enter and reverts with Escape', async () => {
    const { model, backend } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });
    const { area } = editorIn(screen.getByTestId('inspector-input-a'));

    await typeInto(area, 'nominal - 1');
    await fireEvent.keyDown(area, { key: 'Escape' });
    await waitFor(() => expect(area.value).toBe('abs(@measured - nominal)'));
    expect(backend.callsTo('applyEdit')).toHaveLength(0);

    await typeInto(area, 'nominal - 1');
    await fireEvent.keyDown(area, { key: 'Enter', ctrlKey: true });
    expect(lastEdit(backend)).toMatchObject({ binding: { expression: 'nominal - 1' } });
  });

  it('offers completions for the word being typed and inserts the chosen one', async () => {
    const { model } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });
    const row = screen.getByTestId('inspector-input-a');
    const { area } = editorIn(row);

    await typeInto(area, '1 + tol');
    const list = await within(row).findByTestId('expression-suggestions');
    const options = within(list).getAllByRole('option');
    expect(options.map((option) => option.textContent?.trim().split(/\s+/)[0])).toEqual(['tolerance']);
    await fireEvent.click(options[0] as HTMLElement);
    await waitFor(() => expect(area.value).toBe('1 + tolerance'));
  });

  it('chooses a completion with the arrows and closes the list before it gives up the text', async () => {
    const { model } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });
    const row = screen.getByTestId('inspector-input-a');
    const { area } = editorIn(row);
    await typeInto(area, 'm');
    const names = within(await within(row).findByTestId('expression-suggestions')).getAllByRole('option');
    expect(names.length).toBeGreaterThan(1);
    const second = names[1]!.textContent!.trim().split(/\s+/)[0]!;
    await fireEvent.keyDown(area, { key: 'ArrowDown' });
    expect(area.getAttribute('aria-activedescendant')).toBe(names[1]!.id);
    await fireEvent.keyDown(area, { key: 'Tab' });
    await waitFor(() => expect(area.value.startsWith(second)).toBe(true));

    await typeInto(area, 'm');
    await within(row).findByTestId('expression-suggestions');
    await fireEvent.keyDown(area, { key: 'Escape' });
    expect(within(row).queryByTestId('expression-suggestions')).toBeNull();
    expect(area.value).toBe('m');
  });

  it('is coloured by how it is spelled, and never loses a letter', () => {
    const text = 'if @limit > 1.5e3 and not $blobs.count then max(`my name`, "a \\" b") else none // why\n+ "open';
    const parts = spelled(text);
    expect(parts.map((p) => p.text).join('')).toBe(text);
    const as = (what: string) => parts.filter((p) => p.as === what).map((p) => p.text);
    expect(as('word')).toEqual(['if', 'and', 'not', 'then', 'else', 'none']);
    expect(as('reference')).toEqual(['@limit', '$blobs.count']);
    expect(as('number')).toEqual(['1.5e3']);
    expect(as('function')).toEqual(['max']);
    expect(as('name')).toEqual(['`my name`']);
    expect(as('text')).toEqual(['"a \\" b"', '"open']);
    expect(as('comment')).toEqual(['// why']);
  });

  it('turns another source into an expression only when it is applied', async () => {
    const { model, backend } = await ready();
    model.selectedNode = 'check';
    render(Inspector, { model });
    const row = screen.getByTestId('inspector-input-b');
    expect(within(row).queryByTestId('expression-editor')).toBeNull();

    await fireEvent.change(within(row).getByLabelText('Source of B'), { target: { value: 'expression' } });
    const { area, apply, editor } = editorIn(row);
    // The draft reads what the port read before.
    expect(area.value).toBe('tolerance');
    expect(backend.callsTo('applyEdit')).toHaveLength(0);

    await fireEvent.click(within(editor).getByRole('button', { name: 'Cancel' }));
    expect(within(row).queryByTestId('expression-editor')).toBeNull();
    expect((within(row).getByLabelText('Source of B') as HTMLSelectElement).value).toBe('variable');

    await fireEvent.change(within(row).getByLabelText('Source of B'), { target: { value: 'expression' } });
    await fireEvent.click(editorIn(row).apply());
    expect(apply).toBeDefined();
    expect(lastEdit(backend)).toEqual({
      op: 'set_binding',
      node: 'check',
      port: 'b',
      binding: { expression: 'tolerance' },
    });
  });

  it('shows the diagnostics of a stored expression at its port', async () => {
    const { model } = await ready();
    model.selectedNode = 'scaled';
    render(Inspector, { model });
    expect(screen.getByTestId('inspector-diagnostics').textContent).toContain('variable `factor` is not declared');
    const row = screen.getByTestId('inspector-input-a');
    expect(within(row).getByText('A').className).toContain('text-destructive');
  });
});

describe('expressions as the source of a variable', () => {
  it('edits the expression of an execution variable', async () => {
    const { model, backend } = await ready();
    render(WorkflowPanel, { model });
    const upper = screen.getByTestId('variable-upper');
    expect((within(upper).getByLabelText('Source of upper') as HTMLSelectElement).value).toBe('expression');
    const { area, type, problems, apply } = editorIn(upper);
    expect(area.value).toBe('nominal + tolerance');
    await waitFor(() => expect(type()).toBe('Float'));
    expect(backend.callsTo('checkExpression')[0]?.[1]).toEqual({ kind: 'variable', variable: 'upper' });

    // A variable that reads itself is refused by the backend.
    await typeInto(area, 'upper + 1');
    await waitFor(() => expect(problems()).toHaveLength(1));
    expect(problems()[0]?.textContent).toContain('variable-cycle');

    await typeInto(area, 'nominal - tolerance');
    await waitFor(() => expect(problems()).toHaveLength(0));
    await fireEvent.click(apply());
    expect(lastEdit(backend)).toEqual({
      op: 'set_variable',
      id: 'upper',
      variable: { type: 'core.float', scope: 'execution', source: { expression: 'nominal - tolerance' } },
    });
  });
});

describe('expressions on the canvas and in the problems list', () => {
  it('shows the text of the expression next to the port', async () => {
    const { model } = await ready();
    const graph = projectGraph(model.doc!, model.definitions, null, model.types);
    const check = graph.nodes.find((node) => node.id === 'check')!;
    const a = check.data.inputs.find((input) => input.id === 'a')!;
    expect(a.kind).toBe('expression');
    expect(a.detail).toBe('abs(@measured - nominal)');
    // An expression is not a connection: it draws no edge.
    expect(graph.edges).toHaveLength(0);
  });

  it('lists an expression error with its node and port', async () => {
    const { model } = await ready();
    model.bottomTab = 'problems';
    render(BottomPanel, { model });
    const row = screen.getByText('variable `factor` is not declared').closest('button, tr, div') as HTMLElement;
    expect(row.textContent).toContain('scaled');
  });
});

describe('the edit commands the frontend sends', () => {
  it('include an expression binding and an expression source that the backend accepts', () => {
    const bindings = editCommands.filter((command) => JSON.stringify(command).includes('"expression"'));
    expect(bindings.map((command) => command.op).sort()).toEqual(['set_binding', 'set_variable']);
  });
});
