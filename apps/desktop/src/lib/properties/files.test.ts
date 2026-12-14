// Files of the project and the properties that read them: chosen from a list,
// put on a property or on the graph by hand, each time by one change.
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { afterEach, beforeAll, beforeEach, expect, it } from 'vitest';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { ProjectEntry } from '$lib/bindings/ProjectEntry';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { carry, type Surface } from '$lib/graph/carry.svelte';
import Inspector from '$lib/panels/Inspector.svelte';
import ProjectExplorer from '$lib/shell/ProjectExplorer.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { filePorts, readerOf } from './files';

beforeAll(registerBuiltins);
const entry = (path: string, category: ProjectEntry['category']): ProjectEntry => ({ path, category, bytes: 1, references: [] });
const FILES = [entry('parts/good.png', 'image'), entry('parts/bad.PNG', 'image'), entry('bracket.ovpattern.json', 'resource'), entry('notes.txt', 'other')];

let backend: FakeBackend;
let model: AppModel;
let leave = () => {};
const canvas = document.createElement('div');
canvas.getBoundingClientRect = () => new DOMRect(300, 0, 900, 800);

beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  backend.doc.path = 'C:/work/inspect.ovflow.json';
  const load = Object.values(backend.doc.workflow.nodes).find((n) => n && 'type' in n && n.type === 'std.image.load')!;
  load.inputs = { ...load.inputs, path: { const: 'parts/old.png' } };
  model = new AppModel(backend);
  await model.init();
  const project = model.bench.project;
  project.folder = 'C:/work';
  project.entries = project.all = FILES;
  const flow = {
    getZoom: () => 1,
    getViewport: () => ({ x: 300, y: 0, zoom: 1 }),
    setViewport: async () => true,
    setCenter: async () => true,
    screenToFlowPosition: (p: { x: number; y: number }) => ({ x: p.x - 300, y: p.y }),
    flowToScreenPosition: (p: { x: number; y: number }) => ({ x: p.x + 300, y: p.y }),
    getInternalNode: () => undefined,
  } as unknown as Surface['flow'];
  leave = carry.register({ model, flow, element: canvas, enter: () => {} });
});
afterEach(async () => {
  carry.cancel();
  await waitFor(() => expect(carry.phase).toBe('idle'));
  leave();
  document.elementFromPoint = () => null;
});

const loader = () => Object.keys(model.current!.nodes).find((id) => model.graph.nodes.find((n) => n.id === id)?.data.typeId === 'std.image.load')!;
const sent = () => backend.callsTo('applyEdits').map(([commands]) => commands as EditCommand[]);
const picture = () => new Promise((done) => setTimeout(done, 60));

async function take(path: string, x: number, y: number) {
  const row = screen.getByTestId(`file-${path}`);
  row.setPointerCapture = () => {};
  await fireEvent.pointerDown(row, { pointerId: 1, button: 0, clientX: 40, clientY: 200 });
  await fireEvent.pointerMove(row, { pointerId: 1, clientX: 60, clientY: 200 });
  await fireEvent.pointerMove(row, { pointerId: 1, clientX: x, clientY: y });
  await picture();
  return row;
}

it('knows from the definitions and the formats what reads a file', () => {
  const ports = filePorts(fixtures.catalog());
  expect(readerOf(ports, 'a/B.PNG')).toMatchObject({ definition: { id: 'std.image.load' }, port: 'path', resource: false });
  expect(readerOf(ports, 'x.ovpattern.json')).toMatchObject({ definition: { id: 'std.pattern.load' }, resource: true });
  expect(readerOf(ports, 'notes.txt')).toBeNull();
});

it('offers the files of the project that fit, and writes the chosen one as from the workflow', async () => {
  render(Inspector, { model });
  const node = loader();
  model.focusNode(node);
  await fireEvent.click(await screen.findByTestId('choose-file-path'));
  const list = await screen.findByTestId('file-choice');
  expect(within(list).getAllByRole('option').map((o) => o.getAttribute('data-testid'))).toEqual(['choice-parts/bad.PNG', 'choice-parts/good.png']);
  const field = within(list).getByTestId('file-wanted');
  await fireEvent.input(field, { target: { value: 'goo' } });
  await fireEvent.keyDown(field, { key: 'Enter' });
  await waitFor(() => expect(sent()).toEqual([[{ op: 'set_binding', node, port: 'path', binding: { const: 'parts/good.png' } }]]));
  expect(screen.queryByTestId('file-choice')).toBeNull();
});

it('closes the list with Escape and changes nothing', async () => {
  render(Inspector, { model });
  model.focusNode(loader());
  await fireEvent.click(await screen.findByTestId('choose-file-path'));
  await fireEvent.keyDown(await screen.findByTestId('file-wanted'), { key: 'Escape' });
  await waitFor(() => expect(screen.queryByTestId('file-choice')).toBeNull());
  expect(sent()).toEqual([]);
});

it('puts a file on a property that reads it, shown before the hand lets go', async () => {
  render(Inspector, { model });
  render(ProjectExplorer, { model });
  const node = loader();
  model.focusNode(node);
  const property = await screen.findByTestId('inspector-input-path');
  document.elementFromPoint = () => property;
  const row = await take('parts/good.png', 250, 300);
  expect(property.classList.contains('welcome')).toBe(true);
  expect(property.classList.contains('here')).toBe(true);
  expect(carry.slot).toMatchObject({ node, port: { port: 'path' } });
  expect(sent()).toEqual([]);
  await fireEvent.pointerUp(row, { pointerId: 1, clientX: 250, clientY: 300 });
  await waitFor(() => expect(sent()).toEqual([[{ op: 'set_binding', node, port: 'path', binding: { const: 'parts/good.png' } }]]));
  // The click that ends a drag opens nothing.
  await fireEvent.click(row, { detail: 1 });
  expect(model.bench.project.usage).toBeNull();
});

it('does not offer itself to a property that reads something else', async () => {
  render(Inspector, { model });
  render(ProjectExplorer, { model });
  model.focusNode(loader());
  const property = await screen.findByTestId('inspector-input-path');
  document.elementFromPoint = () => property;
  const row = await take('bracket.ovpattern.json', 250, 300);
  expect(property.classList.contains('welcome')).toBe(false);
  expect(carry.slot).toBeNull();
  await fireEvent.pointerUp(row, { pointerId: 1, clientX: 250, clientY: 300 });
  await waitFor(() => expect(carry.phase).toBe('idle'));
  expect(sent()).toEqual([]);
});

it('is on the graph the node that reads it, with what fixes its version: one change', async () => {
  render(ProjectExplorer, { model });
  const row = await take('bracket.ovpattern.json', 900, 700);
  expect(backend.callsTo('referenceResource')).toEqual([['C:/work/bracket.ovpattern.json']]);
  await fireEvent.pointerUp(row, { pointerId: 1, clientX: 900, clientY: 700 });
  await waitFor(() => expect(sent()).toHaveLength(1));
  expect(sent()[0]).toMatchObject([
    { op: 'add_node', node_type: 'std.pattern.load', id: 'load_new' },
    { op: 'set_binding', node: 'load_new', port: 'path', binding: { const: 'bracket.ovpattern.json' } },
  ]);
});

it('says what is wrong with a file before it is put down, and changes nothing', async () => {
  render(ProjectExplorer, { model });
  backend.referenceResource = () => Promise.reject({ kind: 'resource', message: 'the checksum does not match', diagnostics: [] });
  const row = await take('bracket.ovpattern.json', 900, 700);
  await waitFor(() => expect(carry.refused).toContain('checksum'));
  await fireEvent.pointerUp(row, { pointerId: 1, clientX: 900, clientY: 700 });
  await waitFor(() => expect(carry.phase).toBe('idle'));
  expect(sent()).toEqual([]);
});

it('is read in the graph without a hand, too', async () => {
  render(ProjectExplorer, { model });
  expect(screen.queryByTestId('use-notes.txt')).toBeNull();
  await fireEvent.click(screen.getByTestId('use-parts/good.png'));
  await waitFor(() => expect(sent()).toHaveLength(1));
  expect(sent()[0]).toMatchObject([
    { op: 'add_node', node_type: 'std.image.load' },
    { op: 'set_binding', port: 'path', binding: { const: 'parts/good.png' } },
  ]);
});
