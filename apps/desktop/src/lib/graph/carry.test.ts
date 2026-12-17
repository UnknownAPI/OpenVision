// The gesture with a pretended canvas: what the hand does to the document. How
// it looks and where the ports are is checked in a real page (bench/shell.mjs)
// and in the application (e2e/placing.mjs).
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import NodeLibrary from '$lib/panels/NodeLibrary.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { carry, type Surface } from './carry.svelte';
import { connection } from './connection.svelte';

const canvas = document.createElement('div');
canvas.getBoundingClientRect = () => new DOMRect(300, 0, 900, 800);
let leave = () => {};

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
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
  render(NodeLibrary, { model });
  const tile = screen.getByTestId('library-example.image.invert');
  tile.setPointerCapture = () => {};
  return { backend, model, tile };
}
const move = (tile: HTMLElement, x: number, y: number) => fireEvent.pointerMove(tile, { pointerId: 1, clientX: x, clientY: y });
const picture = () => new Promise((done) => setTimeout(done, 60));
async function taken(tile: HTMLElement, x: number, y: number) {
  await fireEvent.pointerDown(tile, { pointerId: 1, button: 0, clientX: 40, clientY: 200 });
  await move(tile, 60, 200);
  await move(tile, x, y);
  await picture();
}

beforeEach(() => localStorage.clear());
afterEach(async () => {
  carry.cancel();
  await waitFor(() => expect(carry.phase).toBe('idle'));
  leave();
});

it('leaves the press of a control inside it to that control', async () => {
  const { model } = await ready();
  const row = document.createElement('div');
  row.innerHTML = '<span>value</span><button>Publish</button>';
  document.body.append(row);
  let captured = 0;
  row.setPointerCapture = () => void (captured += 1);
  row.addEventListener('pointerdown', (e) => carry.press(e, { kind: 'sample', id: 's', name: 's', definition: null, picture: null } as never, model));
  await fireEvent.pointerDown(row.querySelector('button')!, { pointerId: 1, button: 0 });
  expect([captured, carry.phase]).toEqual([0, 'idle']);
  await fireEvent.pointerDown(row.querySelector('span')!, { pointerId: 1, button: 0 });
  expect([captured, carry.phase]).toEqual([1, 'pressed']);
  row.remove();
});

it('is pressed at once, and a click changes nothing', async () => {
  const { backend, tile } = await ready();
  await fireEvent.pointerDown(tile, { pointerId: 1, button: 0, clientX: 40, clientY: 200 });
  expect(carry.phase).toBe('pressed');
  expect(tile.classList.contains('pressed')).toBe(true);
  expect(backend.callsTo('insertionOffer')).toHaveLength(1);
  await fireEvent.pointerUp(tile, { pointerId: 1, clientX: 41, clientY: 200 });
  expect(carry.phase).toBe('idle');
  expect(backend.callsTo('applyEdits')).toEqual([]);
});

it('adds the node where the hand lets go, by one change', async () => {
  const { backend, model, tile } = await ready();
  await taken(tile, 900, 700);
  expect(carry.phase).toBe('held');
  expect(carry.over?.model).toBe(model);
  expect(connection.held?.owner).toBe(model);
  await fireEvent.pointerUp(tile, { pointerId: 1, clientX: 900, clientY: 700 });
  await waitFor(() => expect(carry.phase).toBe('idle'));
  const calls = backend.callsTo('applyEdits');
  expect(calls).toHaveLength(1);
  expect(calls[0]![0]).toMatchObject([{ op: 'add_node', node_type: 'example.image.invert', id: 'invert_new' }]);
  expect(connection.held).toBeNull();
  expect(model.bench.library.recent).toEqual(['example.image.invert']);
});

it('is let go of by Escape, outside a graph and when the window loses the hand', async () => {
  const { backend, tile } = await ready();
  for (const end of [
    () => fireEvent.keyDown(window, { key: 'Escape' }),
    async () => {
      await move(tile, 60, 400);
      await picture();
      await fireEvent.pointerUp(tile, { pointerId: 1, clientX: 60, clientY: 400 });
    },
    () => fireEvent(window, new Event('blur')),
    () => fireEvent.pointerCancel(tile, { pointerId: 1 }),
  ]) {
    await taken(tile, 900, 700);
    expect(carry.phase).toBe('held');
    await end();
    await waitFor(() => expect(carry.phase).toBe('idle'));
    expect(document.documentElement.classList.contains('ov-carrying')).toBe(false);
  }
  expect(backend.callsTo('applyEdits')).toEqual([]);
  expect(backend.callsTo('applyEdit')).toEqual([]);
});

it('says why the graph does not take it, and changes nothing', async () => {
  const { backend, tile } = await ready();
  backend.offer = () => {
    throw new Error('it would run itself');
  };
  await taken(tile, 900, 700);
  await waitFor(() => expect(carry.refused).toContain('it would run itself'));
  await fireEvent.pointerUp(tile, { pointerId: 1, clientX: 900, clientY: 700 });
  await waitFor(() => expect(carry.phase).toBe('idle'));
  expect(backend.callsTo('applyEdits')).toEqual([]);
});

it('is added after the chosen node by Enter in the search, and connected', async () => {
  const { backend, model } = await ready();
  backend.offer = (command) => ({ ...backendOffer(backend, command), inputs: { image: [{ node: 'gray', port: 'image' }] } });
  model.focusNode('gray');
  const search = screen.getByLabelText('Search nodes');
  await fireEvent.input(search, { target: { value: 'invert' } });
  await fireEvent.keyDown(search, { key: 'Enter' });
  await waitFor(() => expect(backend.callsTo('applyEdits')).toHaveLength(1));
  expect(backend.callsTo('applyEdits')[0]![0]).toMatchObject([
    { op: 'add_node', node_type: 'example.image.invert' },
    { op: 'connect', from_node: 'gray', from_port: 'image', to_port: 'image' },
  ]);
});

function backendOffer(backend: FakeBackend, command: unknown) {
  void command;
  const definition = backend.catalog.nodes.find((n) => n.definition.id === 'example.image.invert')!.definition;
  return { node: 'invert_new', definition, inputs: {}, outputs: {}, connections: [] };
}
