// Properties: a number pulled, typed or stepped is one change; what it does is
// seen meanwhile; several nodes are set together, and only what was asked for.
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import type { PreviewRequest } from '$lib/bindings/PreviewRequest';
import type { PreviewView } from '$lib/bindings/PreviewView';
import { settle, stepOf } from '$lib/editors/scrub';
import { registerBuiltins } from '$lib/extensibility/builtins';
import Inspector from '$lib/panels/Inspector.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { SETTLE_MS } from '$lib/state/trying.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { changesOf, type Shared } from './many';

beforeAll(registerBuiltins);
let backend: FakeBackend;
let model: AppModel;
let asked: PreviewRequest[];

beforeEach(async () => {
  backend = new FakeBackend();
  asked = [];
  backend.onPreview = (request) => {
    asked.push(request);
    const run = backend.nextRun;
    return { sequence: asked.length, revision: request.revision, level: request.level, content_hash: 'sha256:0', temporary: [], authoritative: false, report: run.report, node_outputs: run.node_outputs, ran: 1, reused: 1, latency_ns: 1 } as unknown as PreviewView;
  };
  backend.onEdit = (doc, command) => {
    const edit = command as { op: string; node: string; port: string; binding: never };
    const inputs = doc.workflow.nodes[edit.node]?.inputs;
    if (edit.op === 'set_binding' && inputs) inputs[edit.port] = edit.binding;
  };
  backend.doc.workflow.nodes.threshold!.inputs!.threshold = { const: 100 };
  model = new AppModel(backend);
  await model.init();
  render(Inspector, { model });
});

const edits = () => [...backend.callsTo('applyEdit').map(([c]) => c), ...backend.callsTo('applyEdits').flatMap(([c]) => c as unknown[])];
async function threshold() {
  model.focusNode('threshold');
  const row = await screen.findByTestId('inspector-input-threshold');
  return { row, field: within(row).getByRole('textbox') as HTMLInputElement, grip: within(row).getByTestId('scrub') };
}
const rest = (ms: number) => new Promise((done) => setTimeout(done, ms));

describe('a number', () => {
  it('goes in steps that fit its size, its range and its type', () => {
    expect([stepOf(310, false, null), stepOf(45.5, false, null), stepOf(5, false, null), stepOf(0.35, false, null), stepOf(0, false, null)]).toEqual([1, 1, 0.1, 0.01, 0.1]);
    expect([stepOf(100, true, { min: 0, max: 255 }), stepOf(0.5, false, { min: 0, max: 1 }), stepOf(3, true, null)]).toEqual([1, 0.001, 1]);
    expect(settle(0.1 + 0.2, 0.01, false, null)).toBe(0.3);
    expect(settle(12.7, 1, true, { min: 0, max: 10 })).toBe(10);
  });

  it('is pulled as far as the hand goes and is one change when it lets go', async () => {
    const { field, grip } = await threshold();
    await fireEvent.pointerDown(grip, { button: 0, clientX: 50, pointerId: 1 });
    for (const x of [55, 60, 70]) await fireEvent.pointerMove(grip, { clientX: x, pointerId: 1 });
    expect(field.value).toBe('120');
    // Shift goes ten times as far from where it is now, Alt a tenth.
    await fireEvent.pointerMove(grip, { clientX: 72, pointerId: 1, shiftKey: true });
    expect(field.value).toBe('140');
    expect(edits()).toEqual([]);
    await fireEvent.pointerUp(grip, { clientX: 72, pointerId: 1 });
    await waitFor(() => expect(edits()).toEqual([{ op: 'set_binding', node: 'threshold', port: 'threshold', binding: { const: 140 } }]));
    // Nothing had been run: nothing is computed for it either.
    expect(asked).toEqual([]);
  });

  it('comes back with Escape', async () => {
    const { field, grip } = await threshold();
    await fireEvent.pointerDown(grip, { button: 0, clientX: 50, pointerId: 1 });
    await fireEvent.pointerMove(grip, { clientX: 90, pointerId: 1 });
    expect(model.trying.valueOf('threshold', 'threshold')).toBe(140);
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(field.value).toBe('100');
    expect(model.trying.valueOf('threshold', 'threshold')).toBeUndefined();
    await fireEvent.pointerMove(grip, { clientX: 95, pointerId: 1 });
    await fireEvent.pointerUp(grip, { clientX: 95, pointerId: 1 });
    expect(edits()).toEqual([]);
  });

  it('stepped by the arrows is one change when they rest', async () => {
    const { field } = await threshold();
    for (let i = 0; i < 4; i++) await fireEvent.keyDown(field, { key: 'ArrowUp' });
    await fireEvent.keyDown(field, { key: 'ArrowDown', shiftKey: true });
    expect(field.value).toBe('94');
    expect(edits()).toEqual([]);
    await rest(450);
    expect(edits()).toEqual([{ op: 'set_binding', node: 'threshold', port: 'threshold', binding: { const: 94 } }]);
  });

  it('typed is applied with Enter, left alone with Escape, and says what it needs', async () => {
    const { row, field } = await threshold();
    await fireEvent.input(field, { target: { value: '12' } });
    await fireEvent.keyDown(field, { key: 'Escape' });
    expect(field.value).toBe('100');
    await fireEvent.input(field, { target: { value: '1.5' } });
    await fireEvent.blur(field);
    expect(within(row).getByTestId('scalar-problem').textContent).toContain('a whole number');
    expect(field.value).toBe('1.5');
    expect(edits()).toEqual([]);
  });

  it('shows what it does while it is pulled, and the exact result once it is let go of', async () => {
    await model.runWorkflow();
    const { grip } = await threshold();
    const before = model.doc;
    await fireEvent.pointerDown(grip, { button: 0, clientX: 50, pointerId: 1 });
    await fireEvent.pointerMove(grip, { clientX: 60, pointerId: 1 });
    await waitFor(() => expect(asked).toHaveLength(1));
    expect(asked[0]).toMatchObject({ level: 'approximate', node: 'threshold', changes: [{ binding: { const: 110 } }] });
    expect(model.doc).toBe(before);
    await fireEvent.pointerUp(grip, { clientX: 60, pointerId: 1 });
    await waitFor(() => expect(asked.at(-1)).toMatchObject({ level: 'exact', changes: [], revision: model.doc!.revision }));
    expect(edits()).toHaveLength(1);
    await waitFor(() => expect(model.trying.shown?.level).toBe('exact'));
    // It belongs to this state of the workflow only.
    await model.setConstant('threshold', 'threshold', 7);
    expect(model.trying.shown).toBeNull();
  });

  it('typed computes nothing before it is applied', async () => {
    await model.runWorkflow();
    const { field } = await threshold();
    for (const text of ['1', '12', '123']) await fireEvent.input(field, { target: { value: text } });
    await rest(SETTLE_MS + 60);
    expect(asked).toEqual([]);
    // What is drawn over the picture follows it, though.
    expect(model.trying.valueOf('threshold', 'threshold')).toBe(123);
    await fireEvent.blur(field);
    await waitFor(() => expect(edits()).toHaveLength(1));
  });
});

describe('a property', () => {
  it('says that it differs from the default and goes back to it', async () => {
    await threshold();
    const back = screen.getByTestId('reset-threshold');
    expect(back.title).toContain('default is 128');
    await fireEvent.click(back);
    await waitFor(() => expect(edits()).toEqual([{ op: 'set_binding', node: 'threshold', port: 'threshold', binding: null }]));
    await waitFor(() => expect(screen.queryByTestId('reset-threshold')).toBeNull());
  });

  it('pinned stands first for every node of the kind', async () => {
    await threshold();
    await fireEvent.click(screen.getByTestId('about-threshold'));
    await fireEvent.click(screen.getByTestId('pin-threshold'));
    expect(await screen.findByText('Pinned')).toBeTruthy();
    expect(model.memory.get(`pinned:${model.graph.nodes.find((n) => n.id === 'threshold')!.data.typeId}`, '')).toBe('threshold');
  });
});

describe('several nodes', () => {
  it('are set together as one change, and only where the value is another one', async () => {
    const nodes = backend.doc.workflow.nodes;
    nodes.second = structuredClone(nodes.threshold!);
    nodes.second.inputs!.threshold = { const: 50 };
    nodes.third = structuredClone(nodes.threshold!);
    nodes.third.inputs!.threshold = { variable: 'limit' };
    // Opened with them, rather than made one by one.
    cleanup();
    model = new AppModel(backend);
    await model.init();
    render(Inspector, { model });
    model.select(['threshold', 'second', 'third']);
    const row = await screen.findByTestId('shared-threshold');
    expect(within(row).getByTestId('mixed-threshold').textContent).toContain('100, 50');
    expect(row.textContent).toContain('1 reads it from elsewhere');
    await fireEvent.click(within(row).getByTestId('mixed-threshold'));
    const field = within(row).getByRole('textbox');
    await fireEvent.input(field, { target: { value: '70' } });
    await fireEvent.blur(field);
    expect(screen.getByTestId('many-proposed').textContent).toContain('2 changes in 2 nodes');
    expect(edits()).toEqual([]);
    await fireEvent.click(screen.getByTestId('many-apply'));
    await waitFor(() => expect(backend.callsTo('applyEdits')).toHaveLength(1));
    expect(edits()).toEqual(['threshold', 'second'].map((node) => ({ op: 'set_binding', node, port: 'threshold', binding: { const: 70 } })));
  });

  it('with the value already are left alone', () => {
    const s = { port: 'p', values: [{ value: 1, nodes: ['a'] }, { value: 2, nodes: ['b', 'c'] }], settable: ['a', 'b', 'c'], elsewhere: [] } as unknown as Shared;
    expect(changesOf([s], { p: 2 }).map((c) => (c as { node: string }).node)).toEqual(['a']);
    expect(changesOf([s], {})).toEqual([]);
  });
});
