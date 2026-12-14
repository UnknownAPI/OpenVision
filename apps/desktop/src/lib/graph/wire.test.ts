// A connection that is let go of where it cannot end, and what belongs to a
// node. What fits is the backend's answer (crates/ov-session/tests/insertion.rs);
// here is what the window makes of it.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import { command } from '$lib/shell/commands';
import { FakeBackend } from '../../test/fake-backend';
import type { Surface } from './carry.svelte';
import { apart, beginConnection, endConnection, setCandidates } from './connection.svelte';
import { choices, inOrder, letGo, onlyOne, type Open } from './wire';
import WireMenu from './WireMenu.svelte';

const canvas = document.createElement('div');
canvas.getBoundingClientRect = () => new DOMRect(0, 0, 900, 800);
const flow = {
  getZoom: () => 1,
  screenToFlowPosition: (p: { x: number; y: number }) => p,
  flowToScreenPosition: (p: { x: number; y: number }) => p,
  getInternalNode: () => undefined,
} as unknown as Surface['flow'];

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  const surface: Surface = { model, flow, element: canvas, enter: () => {} };
  return { backend, model, surface };
}
const open: Open = { from: { node: 'gray', port: 'image' }, direction: 'output', at: { x: 600, y: 700 }, to: null, ports: [] };
afterEach(endConnection);

it('a connection let go of over nothing asks, a click on a port does not', async () => {
  const { model, surface } = await ready();
  beginConnection('gray', 'image', 'output', model);
  const at = (x: number, y: number, over: Parameters<typeof letGo>[4] = null, side: Parameters<typeof letGo>[5] = null) => letGo(model, surface, { x, y }, { x: 100, y: 100 }, over, side);
  expect(at(105, 103)).toBeNull();
  expect(at(1200, 300)).toBeNull(); // outside the graph
  expect(at(600, 700)).toMatchObject({ from: { node: 'gray', port: 'image' }, to: null });
  expect(at(600, 700, { node: 'ratio', port: 'a' }, 'input')?.to).toEqual({ node: 'ratio', port: 'a' });
  // Two outputs have nothing between them.
  expect(at(600, 700, { node: 'ratio', port: 'result' }, 'output')).toBeNull();
});

it('over a node it goes to the one port that can be meant', async () => {
  const { model } = await ready();
  const ports = (...ids: string[]) => ({ ...open, ports: ids.map((port) => ({ node: 'threshold', port })) });
  expect(onlyOne(model, ports('image'))).toEqual({ node: 'threshold', port: 'image' });
  expect(onlyOne(model, ports('image', 'threshold'))).toBeNull();
  expect(inOrder({ from: open.from, direction: 'input' }, { node: 'a', port: 'b' })).toEqual([{ node: 'a', port: 'b' }, open.from]);
});

it('offers what goes on from there and adds it connected, as one change', async () => {
  const { backend, model, surface } = await ready();
  backend.ends = [
    { node_type: 'example.image.invert', port: 'image', wanted: true },
    { node_type: 'std.image.threshold', port: 'image', wanted: true },
  ];
  let closed = 0;
  render(WireMenu, { model, surface, open, zoom: 1, onclose: () => closed++ });
  const field = await screen.findByTestId('wire-query');
  await screen.findByTestId('wire-example.image.invert');
  expect(screen.getByTestId('wire-title').textContent).toContain('Continue from gray');
  expect(backend.callsTo('applyEdits')).toEqual([]);
  await fireEvent.input(field, { target: { value: 'inv' } });
  await waitFor(() => expect(screen.queryByTestId('wire-std.image.threshold')).toBeNull());
  await fireEvent.keyDown(field, { key: 'Enter' });
  await waitFor(() => expect(backend.callsTo('applyEdits')).toHaveLength(1));
  expect(closed).toBe(1);
  expect(backend.callsTo('applyEdits')[0]![0]).toMatchObject([
    { op: 'add_node', node_type: 'example.image.invert', id: 'invert_new' },
    { op: 'connect', from_node: 'gray', from_port: 'image', to_node: 'invert_new', to_port: 'image' },
  ]);
});

it('offers what makes it fit, put between the two', async () => {
  const { backend, model, surface } = await ready();
  backend.between = [{ node_type: 'example.image.invert', input: 'image', output: 'image' }];
  const [way] = await choices(model, surface, { ...open, to: { node: 'threshold', port: 'image' } });
  expect(backend.callsTo('conversions')).toEqual([[null, { node: 'gray', port: 'image' }, { node: 'threshold', port: 'image' }]]);
  expect(await way!.run()).toBe(true);
  expect(backend.callsTo('applyEdits')[0]![0]).toMatchObject([
    { op: 'add_node' },
    { op: 'connect', from_node: 'gray', to_node: 'invert_new', to_port: 'image' },
    { op: 'connect', from_node: 'invert_new', from_port: 'image', to_node: 'threshold', to_port: 'image' },
  ]);
});

it('follows what a node reads and what reads it, and no one else', async () => {
  const { backend, model } = await ready();
  backend.reaches = { gray: { reads: ['load'], read_by: ['threshold', 'count'] } };
  model.select(['gray']);
  void command('graph.follow').run(model.bench);
  await waitFor(() => expect(model.reach?.node).toBe('gray'));
  expect(apart(model, 'gray')).toBe(false);
  expect(apart(model, 'load')).toBe(false);
  expect(apart(model, 'invert')).toBe(true);
  // Past the node itself there is no way from what it reads to what reads it.
  expect(apart(model, 'load', 'threshold')).toBe(true);
  expect(apart(model, 'gray', 'threshold')).toBe(false);
  void command('graph.follow').run(model.bench);
  await waitFor(() => expect(model.reach).toBeNull());
  expect(apart(model, 'invert')).toBe(false);
});
