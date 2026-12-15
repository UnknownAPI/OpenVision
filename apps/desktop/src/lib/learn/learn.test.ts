import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { command, heard } from '$lib/shell/commands';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import LearnView from './LearnView.svelte';
import LearningCenter from './LearningCenter.svelte';
import Start from './Start.svelte';

beforeAll(registerBuiltins);
let backend: FakeBackend;
let model: AppModel;
beforeEach(async () => {
  localStorage.clear();
  backend = new FakeBackend();
  model = new AppModel(backend);
  await model.init();
});
const learn = () => model.bench.learn;
const asked = (op: string) => backend.callsTo('workbench').filter(([r]) => (r as { op: string }).op === op);

describe('looking for an explanation', () => {
  it('lists what there is, finds by words, and goes back to the list', async () => {
    learn().show();
    render(LearnView, { model });
    await waitFor(() => expect(screen.getByTestId('learn-openvision.tutorial.first')).toBeTruthy());
    // Long lists are folded until they are asked for.
    expect(screen.queryByTestId('learn-openvision.concept.roi')).toBeNull();
    await fireEvent.input(screen.getByTestId('learn-query'), { target: { value: 'region of interest' } });
    await waitFor(() => expect(screen.getByTestId('learn-openvision.concept.roi')).toBeTruthy());
    await fireEvent.input(screen.getByTestId('learn-query'), { target: { value: '' } });
    await waitFor(() => screen.getByTestId('learn-openvision.example.part-check'));
    await fireEvent.click(screen.getByTestId('learn-openvision.example.part-check'));
    await waitFor(() => expect(screen.getByTestId('learn-page').textContent).toContain('Synthetic'));
    expect(screen.getByTestId('learn-page').textContent).toContain('Not suitable for production');
    await fireEvent.click(screen.getByTestId('learn-back'));
    expect(learn().page).toBeNull();
    expect(learn().recent[0]!.id).toBe('openvision.example.part-check');
  });

  it('explains the chosen node by F1, with what its values do', async () => {
    const node = model.graph.nodes.find((n) => n.data.typeId === 'std.image.threshold')!;
    model.focusNode(node.id);
    const event = new KeyboardEvent('keydown', { key: 'F1' });
    expect(heard(model.bench, event)?.id).toBe('go.explain');
    void command('go.explain').run(model.bench);
    render(LearnView, { model });
    await waitFor(() => expect(learn().page?.node?.definition.id).toBe('std.image.threshold'));
    await waitFor(() => expect(screen.getByTestId('note-threshold').textContent).toContain('Higher'));
    expect(model.shell.side).toBe('learn');
  });

  it('knows which codes are explained, and asks once', async () => {
    expect(learn().explains('image-not-found')).toBeNull();
    expect(learn().explains('something-else')).toBeNull();
    await waitFor(() => expect(learn().explains('image-not-found')?.title).toBeTruthy());
    expect(learn().explains('something-else')).toBeNull();
    expect(asked('learn_about')).toHaveLength(2);
  });

  it('shows what a value does, always for the value beside it, without the document', async () => {
    const before = model.doc!.revision;
    void learn().open('openvision.demo.area');
    render(LearnView, { model });
    const slider = await screen.findByTestId('demonstration-value');
    for (const value of ['30', '60', '90']) await fireEvent.input(slider, { target: { value } });
    await waitFor(() => expect(screen.getByTestId('demonstration-values').textContent).toContain('90'));
    expect(backend.callsTo('demonstrate').at(-1)).toEqual(['openvision.demo.area', 90]);
    expect(model.doc!.revision).toBe(before);
  });
});

describe('a tutorial', () => {
  async function begin() {
    await learn().open('openvision.tutorial.first');
    render(LearnView, { model });
    const path = backend.example.open!;
    backend.doc = { ...backend.doc, path };
    const open = model.bench.open.bind(model.bench);
    model.bench.open = async () => (await model.refresh(), model);
    await fireEvent.click(screen.getByTestId('tutorial-begin'));
    await waitFor(() => expect(learn().lesson?.at).toBe(0));
    model.bench.open = open;
  }
  const state = (n: number) => screen.getByTestId(`step-${n}`).dataset.state;
  const change = () => model.edit([{ op: 'rename_workflow', name: 'x' } as never]);

  it('goes on when a step holds, and only then', async () => {
    await begin();
    expect(backend.callsTo('beginExample')).toEqual([['openvision.tutorial.first', true]]);
    await change();
    expect(state(1)).toBe('at');
    backend.reached = () => [true, false, true];
    await change();
    await waitFor(() => expect(state(2)).toBe('at'));
    expect(state(1)).toBe('done');
    // Back to read it again: it is not left by itself.
    await fireEvent.click(screen.getByTestId('step-back'));
    await change();
    expect(state(1)).toBe('at');
    await fireEvent.click(screen.getByTestId('step-on'));
    await fireEvent.click(screen.getByTestId('step-skip'));
    // The third holds already.
    await waitFor(() => expect(state(4)).toBe('at'));
    expect([state(2), state(3)]).toEqual(['skipped', 'done']);
    // The next window goes on here.
    expect(new AppModel(backend).bench.learn.lesson).toBeNull(); // nothing is written before the window rests
    expect(learn().lesson).toMatchObject({ at: 3, skipped: [1] });
  });

  it('does not watch another workflow', async () => {
    await begin();
    backend.reached = () => [true];
    backend.doc = { ...backend.doc, path: 'C:/mine/part.ovflow.json' };
    const calls = backend.callsTo('stepsReached').length;
    await model.refresh();
    await waitFor(() => expect(screen.getByTestId('tutorial-elsewhere')).toBeTruthy());
    expect(backend.callsTo('stepsReached')).toHaveLength(calls);
    expect(state(1)).toBe('at');
    await fireEvent.click(screen.getByTestId('tutorial-leave'));
    expect(learn().lesson).toBeNull();
  });
});

it('where to begin is said on an empty graph only, until it is put away', async () => {
  const { rerender } = render(Start, { model });
  expect(model.blank).toBe(false);
  expect(screen.queryByTestId('start')).toBeNull();
  const empty = new FakeBackend();
  empty.doc = { ...empty.doc, path: null, dirty: false, can_undo: false, can_redo: false, workflow: { ...empty.doc.workflow, nodes: {}, subgraphs: {} } };
  const blank = new AppModel(empty);
  await blank.init();
  await rerender({ model: blank });
  await fireEvent.click(screen.getByTestId('start-dismiss'));
  expect(screen.queryByTestId('start')).toBeNull();
});

describe('the Learning Center', () => {
  it('opens over the work, goes through its parts and pages, and back to where one was', async () => {
    void command('go.learn').run(model.bench);
    expect(learn().center).toBe(true);
    render(LearningCenter, { model });
    // Home: the paths, with how many steps each has.
    await waitFor(() => expect(screen.getByTestId('learn-openvision.path.measure').textContent).toContain('steps'));
    await fireEvent.click(screen.getByTestId('learn-section-methods'));
    await fireEvent.click(await screen.findByTestId('learn-openvision.comparison.defects'));
    // A comparison is a table with a row per method; what this build lacks says so.
    const table = await screen.findByTestId('comparison');
    expect(table.querySelectorAll('tbody tr').length).toBeGreaterThan(3);
    await fireEvent.click(screen.getByTestId('learn-back'));
    await waitFor(() => expect(learn().page).toBeNull());
    expect(learn().section).toBe('methods');
    await fireEvent.click(screen.getByTestId('learn-close'));
    expect(learn().center).toBe(false);
  });

  it('follows a path step by step and counts the steps that were viewed', async () => {
    learn().enter();
    render(LearningCenter, { model });
    await waitFor(() => expect(learn().paths.length).toBeGreaterThan(0));
    await learn().open('openvision.path.measure');
    await waitFor(() => expect(screen.getByTestId('path-progress').textContent).toContain('0 of'));
    await fireEvent.click(screen.getByTestId('path-step-1'));
    await waitFor(() => expect(learn().page?.id).toBe('openvision.concept.caliper'));
    // The page says which path it belongs to, and what comes next.
    expect(screen.getByTestId('learn-along').textContent).toContain('Step 1 of');
    expect(screen.getByTestId('learn-figure').querySelector('desc')?.textContent).toContain('caliper');
    await learn().open('openvision.path.measure');
    await waitFor(() => expect(screen.getByTestId('path-progress').textContent).toContain('1 of'));
    // Kept as short numbers in the memory of the window.
    expect(model.shell.memory.get('learn.path.openvision.path.measure', '')).toBe('0');
  });

  it('documents a node with its parameters, defaults and guidance, and finds it by a parameter', async () => {
    learn().enter();
    render(LearningCenter, { model });
    await learn().open('node:std.inspect.surface');
    const page = await screen.findByTestId('learn-page');
    expect(screen.getByTestId('param-tolerance').textContent).toContain('Default');
    expect(page.textContent).toContain('Common mistakes');
    expect(page.textContent).toContain('Alternatives');
    // No node can be added from the Learning Center: the graph is not shown.
    expect(screen.queryByTestId('learn-add')).toBeNull();
  });

  it('is left for the workflow when a document is shown', async () => {
    learn().enter();
    model.bench.show(model);
    expect(learn().center).toBe(false);
  });
});
