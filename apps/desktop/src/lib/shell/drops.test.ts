// What is carried from one part of the window to another: a sample of a study
// into its workflow, a result onto a property, a viewer, what is watched.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import DatasetStudio from '$lib/data/DatasetStudio.svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { carry } from '$lib/graph/carry.svelte';
import { literalOf, resultOf } from '$lib/graph/results';
import DebugPanel from '$lib/panels/DebugPanel.svelte';
import Inspector from '$lib/panels/Inspector.svelte';
import WorkflowPanel from '../../test/WorkflowViews.svelte';
import ShapeQuestionHost from '../../test/ShapeQuestionHost.svelte';
import type { LayoutUpdate } from '$lib/bindings/LayoutUpdate';
import { AppModel } from '$lib/state/app.svelte';
import { aside, Form, formOf } from '$lib/graph/forms.svelte';
import MeasurePanel from '$lib/panels/MeasurePanel.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import Places from './PlaceSwitch.svelte';
import RunBar from './RunBar.svelte';
import { debugPlace, viewerPlace } from './drops';
import { look, pictureOf } from './sample';

beforeAll(registerBuiltins);
for (const side of ['clientWidth', 'clientHeight'] as const) vi.spyOn(HTMLElement.prototype, side, 'get').mockReturnValue(800);

const WORKFLOW = 'C:/work/inspect.ovflow.json';
const AGAIN = { sample: 's000001', name: 'plate001', file: 'C:/sets/plates/a.png', workflow: WORKFLOW, inputs: { image_path: 'C:/sets/plates/a.png', threshold: 90 }, variables: {}, differs: ['inspect.ovflow.json was changed since the study'] };
let backend: FakeBackend;
let model: AppModel;

beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  backend.doc.path = WORKFLOW;
  backend.data.answers.sample_inputs = structuredClone(AGAIN) as never;
  model = new AppModel(backend);
  await model.init();
  await model.runWorkflow();
});
afterEach(async () => {
  carry.cancel();
  await waitFor(() => expect(carry.phase).toBe('idle'));
  document.elementFromPoint = () => null;
});

const at = (id: string) => screen.getByTestId(id);
/** What was given to run with, the last of each. */
const runInputs = () => Object.fromEntries(backend.callsTo('updateLayout').flatMap(([update]) => ((update as LayoutUpdate).op === 'set_run_input' ? [[(update as { id: string }).id, (update as { value: unknown }).value]] : [])));
const edits = () => backend.callsTo('applyEdit').map(([command]) => command);
const frames = (ms = 60) => new Promise((done) => setTimeout(done, ms));
const move = (x: number, y: number, more = {}) => fireEvent.pointerMove(window, { pointerId: 1, clientX: x, clientY: y, ...more });
const drop = (x = 250, y = 300) => fireEvent.pointerUp(window, { pointerId: 1, clientX: x, clientY: y });
async function take(source: HTMLElement, target: HTMLElement | null, more = {}): Promise<void> {
  source.setPointerCapture = () => {};
  await fireEvent.pointerDown(source, { pointerId: 1, button: 0, clientX: 40, clientY: 200 });
  if (target) document.elementFromPoint = () => target;
  await move(60, 200, more);
  await move(250, 300, more);
  await frames();
}
async function study(): Promise<void> {
  await model.data.enter();
  await model.data.openAt('C:/sets/plates');
  render(DatasetStudio, { model });
  await fireEvent.click(at('data-tab-evaluate'));
  await fireEvent.click(await screen.findByTestId('study-e0001'));
  await fireEvent.click(await screen.findByTestId('study-tab-results'));
  await fireEvent.click(await screen.findByTestId('result-s000001'));
  await screen.findByTestId('result-detail');
}

describe('a sample of a study', () => {
  it('is debugged in the workflow of the study, as the study gave it, and what differs is said', async () => {
    await study();
    await fireEvent.click(await screen.findByTestId('result-debug'));
    await waitFor(() => expect(backend.callsTo('debugWorkflow')).toHaveLength(1));
    expect(backend.data.callsTo('sample_inputs')).toEqual([{ op: 'sample_inputs', sample: 's000001', study: 'e0001', level: 0 }]);
    expect(runInputs()).toMatchObject(AGAIN.inputs);
    expect(model.data.open).toBe(false);
    // Without a breakpoint it waits at the first node.
    expect(backend.callsTo('debugWorkflow')[0]![0]).toMatchObject({ pause_at_start: true });
    expect(model.bench.active.notice).toContain('Differs from the study: inspect.ovflow.json was changed since the study');
    // What is run with is a matter of the editor: the workflow stays as it is.
    expect(edits()).toEqual([]);
  });

  it('is carried out of the studio: the workflow opens under the hand', async () => {
    await study();
    render(Places, { model });
    const { unmount } = render(RunBar, { model });
    const way = at('open-workflow');
    const row = at('result-s000001');
    expect(at('place').getAttribute('aria-expanded')).toBe('false');
    await take(row, way);
    // Picked up, the places it can go to are shown without a click.
    expect(at('place').getAttribute('aria-expanded')).toBe('true');
    expect(way.hasAttribute('data-here')).toBe(true);
    await waitFor(() => expect(model.data.open).toBe(false), { timeout: 2000 });
    row.remove();
    await fireEvent(row, new Event('lostpointercapture'));
    expect(carry.phase).toBe('held');
    const debug = at('debug-run');
    document.elementFromPoint = () => debug;
    await move(260, 300);
    await frames();
    expect(carry.does).toContain('Debug with');
    await drop(260);
    await waitFor(() => expect(backend.callsTo('debugWorkflow')).toHaveLength(1));
    expect(runInputs()).toMatchObject(AGAIN.inputs);
    unmount();
  });

  it('gives another workflow the picture, not the values of the study', async () => {
    backend.data.answers.sample_inputs = { ...AGAIN, workflow: 'C:/work/another.ovflow.json' } as never;
    await model.data.enter();
    await model.data.openAt('C:/sets/plates');
    const picture = { called: 'plate001', inputs: () => model.data.ask({ op: 'sample_inputs', sample: 's000001' }) };
    expect(await look(model.bench, picture, 'run', model)).toBe(true);
    expect(runInputs()).toEqual({ image_path: AGAIN.file });
  });

  it('whose file is gone changes nothing, and why is said', async () => {
    backend.data.failures.set('sample_inputs', { kind: 'missing-file', message: 'the file is not there' });
    await model.data.enter();
    await model.data.openAt('C:/sets/plates');
    const picture = { called: 'plate001', inputs: () => model.data.ask({ op: 'sample_inputs', sample: 's000001' }) };
    expect(await look(model.bench, picture, 'run', model)).toBe(false);
    expect(model.error?.message).toContain('not there');
    expect(runInputs()).toEqual({});
  });
});

it('puts a picture on an input of the workflow without running it', async () => {
  render(WorkflowPanel, { model });
  const ran = backend.callsTo('runWorkflow').length;
  const source = document.createElement('button');
  document.body.append(source);
  source.addEventListener('pointerdown', (e) => carry.press(e, { kind: 'sample', id: 's1', name: 'b', definition: null, picture: pictureOf('C:/p/b.png', 'b') }, model));
  await take(source, at('run-with-image_path'));
  expect(carry.does).toBe('Run with b as image_path for future runs');
  await drop();
  await waitFor(() => expect(runInputs().image_path).toBe('C:/p/b.png'));
  expect(backend.callsTo('runWorkflow')).toHaveLength(ran);
  // A number takes no picture.
  expect(screen.queryByTestId('run-with-threshold')).toBeTruthy();
  source.remove();
});

describe('a result', () => {
  const counted = () => resultOf(model, { node: 'count', port: 'count', type: 'core.int', value: 1234, path: 'count', image: false });

  it('on a property is read from its node, and with Ctrl written down as it is now', async () => {
    backend.candidates = [{ node: 'threshold', port: 'threshold' }];
    const source = document.createElement('button');
    document.body.append(source);
    source.addEventListener('pointerdown', (e) => carry.press(e, counted(), model));
    render(Inspector, { model });
    model.focusNode('threshold');
    const property = await screen.findByTestId('inspector-input-threshold');
    await take(source, property);
    expect(carry.does).toContain('reads count.count in every run');
    await move(251, 300, { ctrlKey: true });
    await frames();
    expect(carry.does).toContain('a copy of the current value');
    await drop();
    await waitFor(() => expect(edits()).toEqual([{ op: 'set_binding', node: 'threshold', port: 'threshold', binding: { const: 1234 } }]));
    await waitFor(() => expect(carry.phase).toBe('idle'));
    await take(source, property);
    await drop();
    await waitFor(() => expect(edits()).toHaveLength(2));
    expect(edits()[1]).toEqual({ op: 'connect', from_node: 'count', from_port: 'count', to_node: 'threshold', to_port: 'threshold' });
    source.remove();
  });

  it('that fits nowhere is not taken, and Escape changes nothing', async () => {
    render(Inspector, { model });
    model.focusNode('load');
    const property = await screen.findByTestId('inspector-input-path');
    const source = document.createElement('button');
    document.body.append(source);
    source.addEventListener('pointerdown', (e) => carry.press(e, counted(), model));
    await take(source, property);
    expect(property.hasAttribute('data-takes')).toBe(false);
    await fireEvent.keyDown(window, { key: 'Escape' });
    await waitFor(() => expect(carry.phase).toBe('idle'));
    await drop();
    expect(edits()).toEqual([]);
    source.remove();
  });

  it('is watched, and an image is shown or put beside the other', async () => {
    render(DebugPanel, { model });
    const watch = debugPlace(model);
    expect(watch.does(counted(), { copy: false, x: 0 })).toBe('Compute count.count at every pause');
    await watch.take(counted(), { copy: false, x: 0 });
    expect(model.debug.watches).toEqual(['$count.count']);

    const image = resultOf(model, { node: 'gray', port: 'image', type: 'core.image', value: null, path: 'gray', image: true });
    const viewer = viewerPlace(model, 'primary');
    expect(viewer.does(counted(), { copy: false, x: 0 })).toBeNull();
    await viewer.take(image, { copy: false, x: 0.2 });
    expect(model.imageSelection).toEqual({ node: 'gray', port: 'image' });
    expect(model.comparing).toBe(false);
    await viewer.take(image, { copy: false, x: 0.8 });
    expect([model.comparing, model.compareKey]).toEqual([true, 'gray:image']);
  });

  it('is written down only when all of it is there', () => {
    expect(literalOf({ kind: 'list', type: 'core.int', len: 3, items: [1, 2] } as never)).toBeUndefined();
    expect(literalOf({ kind: 'list', type: 'core.int', len: 2, items: [1, 2] } as never)).toEqual([1, 2]);
    expect(literalOf({ kind: 'struct', type: 'std.point2d', fields: [{ name: 'x', value: 1 }, { name: 'y', value: 2 }] } as never)).toEqual({ x: 1, y: 2 });
  });
});

describe('a shape', () => {
  const RECTANGLE = { center: { x: 3, y: 2, frame: 'image' }, width: 4, height: 2 };
  const on = { width: 32, height: 24 };
  beforeEach(async () => {
    backend = new FakeBackend();
    backend.doc = fixtures.spatialDocument();
    backend.nextRun = fixtures.spatialRun();
    model = new AppModel(backend);
    await model.init();
    aside.item = null;
  });
  const PLAIN = { a: 1, b: 0, c: 0, d: 1, tx: 0, ty: 0 };
  const space = (size = on) => ({ ...size, frame: 'image', to_frame: PLAIN, to_source: PLAIN, source: 7 });
  const measured = (size = on) => formOf('rectangle #1', new Form('load.image', space(size), Promise.resolve([{ type: 'std.rectangle', value: RECTANGLE }])));

  it('that was measured is dragged to a property that takes one: one edit, and its frame is said', async () => {
    const tool = model.measuresOf('primary');
    await model.runWorkflow();
    const handle = model.run!.node_outputs.load![0]!.image!.handle;
    tool.show('load.image', handle, { name: 'load.image', space: space() });
    tool.kind = 'rectangle';
    render(MeasurePanel, { model, tool });
    render(Inspector, { model });
    model.select(['box']);
    const identity = (x: number, y: number): [number, number] => [x, y];
    tool.press(identity, [1, 1], 1, 1);
    tool.move([5, 3]);
    tool.release();
    const row = await screen.findByTestId('measurement-1');
    const property = await screen.findByTestId('inspector-input-value');
    await take(row.querySelector('button')!, property);
    await waitFor(() => expect(carry.does).toContain('becomes rectangle #1, in the frame “image”'));
    expect(backend.callsTo('shapeValues')[0]).toEqual([handle, { shape: 'rectangle', x: 1, y: 1, width: 4, height: 2 }]);
    await drop();
    await waitFor(() => expect(edits()).toEqual([{ op: 'set_binding', node: 'box', port: 'value', binding: { const: RECTANGLE } }]));
  });

  it('that a property does not take is not taken, and nothing changes', async () => {
    render(Inspector, { model });
    model.select(['box']);
    const circle = new Form('load.image', space(), Promise.resolve([{ type: 'std.circle', value: 1 }]));
    aside.toggle(formOf('circle #1', circle));
    await waitFor(() => expect(circle.values).toHaveLength(1));
    await screen.findByTestId('inspector-input-value');
    expect(screen.queryByTestId('use-aside-value')).toBeNull();
    expect(edits()).toEqual([]);
  });

  it('set aside is used with a button', async () => {
    render(Inspector, { model });
    model.select(['box']);
    aside.toggle(measured());
    await fireEvent.click(await screen.findByTestId('use-aside-value'));
    await waitFor(() => expect(edits()).toEqual([{ op: 'set_binding', node: 'box', port: 'value', binding: { const: RECTANGLE } }]));
    await waitFor(() => expect(aside.item).toBeNull());
  });

  it('of another picture is used on a property only after a person said how it belongs there', async () => {
    const unknown = { relation: 'unrelated', assumed: null, shape: null, moved: false, pixels: null, problem: { code: 'images-not-registered', message: 'nothing says their pixels correspond' }, choices: ['same_pixels'] } as const;
    backend.placedShape = (shape, assume) => (assume ? { ...unknown, assumed: assume, shape, choices: [] } : { ...unknown, choices: ['same_pixels'] });
    render(Inspector, { model });
    render(ShapeQuestionHost);
    model.select(['box']);
    aside.toggle(measured());
    const use = await screen.findByTestId('use-aside-value');
    await waitFor(() => expect(use.title).toContain('you choose how coordinates are mapped'));
    await fireEvent.click(use);
    expect((await screen.findByTestId('shape-problem')).textContent).toBe('Nothing says their pixels correspond.');
    await fireEvent.click(screen.getByTestId('assume-nothing'));
    await waitFor(() => expect(screen.queryByTestId('shape-question')).toBeNull());
    expect(edits()).toEqual([]);
    expect(aside.item).not.toBeNull();
    await fireEvent.click(use);
    await fireEvent.click(await screen.findByTestId('assume-same_pixels'));
    await waitFor(() => expect(edits()).toEqual([{ op: 'set_binding', node: 'box', port: 'value', binding: { const: RECTANGLE } }]));
    expect(aside.item).toBeNull();
  });

  it('is never used where the pictures cannot be one, whatever their size', async () => {
    backend.placedShape = () => ({ relation: 'unrelated', assumed: null, shape: null, moved: false, pixels: null, problem: { code: 'images-not-registered', message: 'no' }, choices: [] });
    render(Inspector, { model });
    model.select(['box']);
    aside.toggle(measured());
    await waitFor(() => expect(backend.callsTo('placeShape').length).toBeGreaterThan(0));
    await frames();
    expect(screen.queryByTestId('use-aside-value')).toBeNull();
  });

  it('on a sample is a proposal the service makes; what it cannot know a person says', async () => {
    await model.data.enter();
    await model.data.openAt('C:/sets/plates');
    model.data.tab = 'annotate';
    render(DatasetStudio, { model });
    render(ShapeQuestionHost);
    await waitFor(() => expect(model.data.annotate.shown).not.toBeNull());
    await waitFor(() => expect(model.data.annotate.cls).toBe('dirt'));
    backend.data.unrelated = [];
    aside.toggle(measured());
    await frames();
    expect(screen.queryByTestId('propose-aside')).toBeNull();
    backend.data.unrelated = ['same_pixels'];
    aside.item = measured();
    await fireEvent.click(await screen.findByTestId('propose-aside'));
    await fireEvent.click(await screen.findByTestId('assume-same_pixels'));
    const made = () => (backend.data.callsTo('carry') as { apply: boolean }[]).filter((c) => c.apply);
    await waitFor(() => expect(made()).toHaveLength(1));
    expect(made()[0]).toEqual({
      op: 'carry', sample: 's000001', class: 'dirt', shape: { type: 'std.rectangle', value: RECTANGLE }, from: { name: 'load.image', picture: space() }, assume: 'same_pixels', apply: true,
    });
    await waitFor(() => expect(aside.item).toBeNull());
    expect(edits()).toEqual([]);
  });
});
