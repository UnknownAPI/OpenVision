// The debugger in the editor (docs/debugging.md): breakpoints are set in
// the inspector, a debug run pauses in the backend's one real run, the
// editor shows where and with which values, and steps or continues it.
import { beforeAll, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import type { PauseView } from '$lib/bindings/PauseView';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import BottomPanel from './BottomPanel.svelte';
import Inspector from './Inspector.svelte';
import Tools from '../../test/Tools.svelte';

beforeAll(registerBuiltins);

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  return { backend, model };
}

function pause(backend: FakeBackend, sequence: number, node: string, computed: string[]): PauseView {
  const outputs = backend.nextRun.node_outputs;
  return {
    sequence,
    frames: [],
    node,
    when: 'before',
    reason: sequence === 1 ? 'breakpoint' : 'step',
    node_outputs: Object.fromEntries(computed.map((id) => [id, outputs[id] ?? []])),
    variables: [],
    around: [],
    watches: [],
  };
}

describe('the debugger', () => {
  it('sets breakpoints in the inspector and marks the node on the canvas', async () => {
    const { model } = await ready();
    model.focusNode('threshold');
    render(Inspector, { model });
    await fireEvent.click(screen.getByTestId('breakpoint-before'));
    expect(model.debug.breakpoints).toEqual([{ node: 'threshold', when: 'before' }]);
    expect(model.graph.nodes.find((n) => n.id === 'threshold')?.data.breakpoints).toEqual(['before']);
    await fireEvent.click(screen.getByTestId('breakpoint-after'));
    await fireEvent.click(screen.getByTestId('breakpoint-before'));
    expect(model.debug.breakpoints).toEqual([{ node: 'threshold', when: 'after' }]);
    // A breakpoint of a node that no longer exists is not sent.
    model.debug.breakpoints = [...model.debug.breakpoints, { node: 'gone', when: 'before' }];
    expect(model.debug.live).toEqual([{ node: 'threshold', when: 'after' }]);
  });

  it('marks nodes where they are drawn: before, and then not at all', async () => {
    const { model } = await ready();
    await model.debug.toggle('gray', 'after');
    await model.debug.mark(['gray', 'count']);
    expect(model.debug.breakpoints).toEqual([]);
    await model.debug.mark(['gray', 'count']);
    expect(model.debug.breakpoints).toEqual([{ node: 'gray', when: 'before' }, { node: 'count', when: 'before' }]);
  });

  it('pauses, shows the values computed so far, steps and continues the one run', async () => {
    const { backend, model } = await ready();
    await model.debug.toggle('threshold', 'before');
    backend.pauses = [pause(backend, 1, 'threshold', ['load', 'gray', 'invert']), pause(backend, 2, 'count', ['load', 'gray', 'invert', 'threshold'])];
    render(Tools, { model });
    render(BottomPanel, { model });
    await fireEvent.click(screen.getByTestId('debug-run'));
    expect(backend.callsTo('debugWorkflow')).toEqual([[{ breakpoints: [{ node: 'threshold', when: 'before' }], events: [], watches: [], pause_at_start: false }, null]]);
    await waitFor(() => expect(screen.getByTestId('debug-paused').textContent).toContain('threshold'));
    expect(model.bottomTab).toBe('debug');
    expect(screen.getByTestId('debug-status').textContent).toContain('Paused before');
    expect(screen.getByTestId('debug-value-gray-image')).toBeTruthy();
    expect(screen.queryByTestId('debug-value-threshold-image')).toBeNull();
    // The canvas and inspector show the paused run, not the last one.
    expect(model.graph.nodes.find((n) => n.id === 'threshold')?.data.paused).toBe('before');
    expect(model.outputsOf('threshold')).toEqual([]);
    expect(model.outputsOf('gray')).toEqual(backend.nextRun.node_outputs.gray);
    // While paused the run is not started again, by hand or automatically.
    await model.runWorkflow();
    expect(backend.callsTo('runWorkflow')).toHaveLength(0);

    await fireEvent.click(screen.getByTestId('debug-step-over'));
    expect(backend.callsTo('debugCommand')).toEqual([['step_over']]);
    await waitFor(() => expect(screen.getByTestId('debug-paused').textContent).toContain('count'));
    // What the step made is marked; the graph shows this run and not the last.
    expect(screen.getByTestId('debug-value-threshold-image').dataset.fresh).toBe('true');
    expect(screen.getByTestId('debug-value-gray-image').dataset.fresh).toBe('false');
    const drawn = (id: string) => model.graph.nodes.find((n) => n.id === id)!.data;
    expect([drawn('gray').status, drawn('count').status, drawn('count').outputs[0]?.valueText]).toEqual(['ok', null, '']);

    await fireEvent.click(screen.getByTestId('debug-continue'));
    await waitFor(() => expect(model.debug.active).toBe(false));
    expect(model.running).toBe(false);
    expect(model.debug.paused).toBeNull();
    expect(model.run).not.toBeNull();
    // One goes on looking at the debugger (known problem 40).
    expect(model.bottomTab).toBe('debug');
    expect(screen.queryByTestId('debug-controls')).toBeNull();
  });

  it('runs on to a node and shows paused images in the viewer without pinning', async () => {
    const { backend, model } = await ready();
    backend.pauses = [pause(backend, 1, 'threshold', ['load', 'gray']), { ...pause(backend, 2, 'count', ['load', 'gray', 'invert', 'threshold']), reason: 'run_to' }];
    model.focusNode('threshold');
    render(Inspector, { model });
    render(BottomPanel, { model });
    render(Tools, { model });
    // No debug run yet: "run to here" starts one that goes to the node.
    await fireEvent.click(screen.getByTestId('run-to-node'));
    await waitFor(() => expect(backend.callsTo('debugWorkflow')).toEqual([[{ breakpoints: [], events: [], watches: [], pause_at_start: false }, { node: 'threshold', when: 'before' }]]));
    await waitFor(() => expect(screen.getByTestId('debug-paused').textContent).toContain('threshold'));
    // While paused: on to another node.
    model.focusNode('count');
    await waitFor(() => expect(screen.getByTestId('run-to-node')).toBeTruthy());
    await fireEvent.click(screen.getByTestId('run-to-node'));
    expect(backend.callsTo('debugRunTo')).toEqual([[{ node: 'count', when: 'before' }]]);
    await waitFor(() => expect(screen.getByTestId('debug-paused').textContent).toContain('run to'));
    // A paused image is shown by key, and nothing is pinned.
    expect(model.debug.pausedImages.map((i) => i.key)).toContain('paused:0:gray:image');
    model.debug.showImage('paused:0:gray:image');
    expect(model.pins).toHaveLength(0);
    expect(backend.callsTo('pinImage')).toHaveLength(0);
    await fireEvent.click(screen.getByTestId('debug-continue'));
    await waitFor(() => expect(model.debug.active).toBe(false));
    expect(model.debug.shownImage).toBeNull();
  });

  it('follows breakpoint changes during a debug run and ends a paused run when cancelled', async () => {
    const { backend, model } = await ready();
    backend.pauses = [pause(backend, 1, 'load', [])];
    render(Tools, { model });
    const run = model.debug.start(true);
    expect(backend.callsTo('debugWorkflow')).toEqual([[{ breakpoints: [], events: [], watches: [], pause_at_start: true }, null]]);
    await waitFor(() => expect(model.debug.paused?.node).toBe('load'));
    await model.debug.toggle('count', 'after');
    expect(backend.callsTo('setDebugSettings')).toEqual([[{ breakpoints: [{ node: 'count', when: 'after' }], events: [], watches: [], pause_at_start: false }]]);
    await fireEvent.click(screen.getByTestId('run-cancel'));
    await run;
    expect(model.debug.active).toBe(false);
    expect(model.running).toBe(false);
  });

  it('pauses on conditions and events, and takes them to a run in progress', async () => {
    const { backend, model } = await ready();
    await model.debug.toggle('threshold', 'before');
    render(BottomPanel, { model });
    model.bottomTab = 'debug';
    await waitFor(() => expect(screen.getByTestId('breakpoint-condition-threshold')).toBeTruthy());
    await fireEvent.change(screen.getByTestId('breakpoint-condition-threshold'), { target: { value: '$threshold.value > 3' } });
    await fireEvent.change(screen.getByTestId('breakpoint-iteration-threshold'), { target: { value: '2' } });
    await fireEvent.click(screen.getByTestId('pause-on-failure'));
    expect(model.debug.settings()).toEqual({ breakpoints: [{ node: 'threshold', when: 'before', condition: '$threshold.value > 3', iteration: 2 }], events: ['failure'], watches: [], pause_at_start: false });
    expect(backend.callsTo('setDebugSettings')).toEqual([]);
    backend.pauses = [pause(backend, 1, 'threshold', [])];
    const run = model.debug.start();
    await waitFor(() => expect(model.debug.paused).not.toBeNull());
    await fireEvent.click(screen.getByTestId('pause-on-rejection'));
    expect((backend.callsTo('setDebugSettings')[0] as [{ events: string[] }])[0].events).toEqual(['failure', 'rejection']);
    await model.debug.command('continue');
    await run;
  });

  it('keeps its marks with the workflow they were set in', async () => {
    const { model } = await ready();
    await model.debug.toggle('threshold', 'before');
    await model.debug.watch('1 + 1');
    await model.refresh();
    expect([model.debug.breakpoints.length, model.debug.watches.length]).toEqual([1, 1]);
    await model.newDocument();
    expect([model.debug.breakpoints.length, model.debug.watches.length]).toEqual([0, 0]);
  });

  it('computes an expression where the run waits, and watches one', async () => {
    const { backend, model } = await ready();
    backend.pauses = [pause(backend, 1, 'threshold', [])];
    backend.expressions.set('1 + 1', { expression: '1 + 1', depth: 0, value: 2 });
    render(BottomPanel, { model });
    model.bottomTab = 'debug';
    const run = model.debug.start();
    await waitFor(() => expect(screen.getByTestId('debug-expression')).toBeTruthy());
    await fireEvent.input(screen.getByTestId('debug-expression'), { target: { value: '1 + 1' } });
    await fireEvent.click(screen.getByTestId('debug-evaluate'));
    await waitFor(() => expect(screen.getByTestId('debug-answer').textContent).toContain('2'));
    await fireEvent.click(screen.getByTestId('debug-watch'));
    await waitFor(() => expect(model.debug.watches).toEqual(['1 + 1']));

    // One that cannot be read is refused and not kept.
    backend.failures.set('setDebugSettings', { kind: 'debug', message: 'expected a value', diagnostics: [] });
    expect(await model.debug.watch('1 +')).toBe(false);
    expect(model.debug.watches).toEqual(['1 + 1']);
    await model.debug.command('continue');
    await run;
  });
});
