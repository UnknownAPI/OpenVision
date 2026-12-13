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
import Toolbar from './Toolbar.svelte';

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

  it('pauses, shows the values computed so far, steps and continues the one run', async () => {
    const { backend, model } = await ready();
    await model.debug.toggle('threshold', 'before');
    backend.pauses = [pause(backend, 1, 'threshold', ['load', 'gray', 'invert']), pause(backend, 2, 'count', ['load', 'gray', 'invert', 'threshold'])];
    render(Toolbar, { model });
    render(BottomPanel, { model });
    await fireEvent.click(screen.getByTestId('debug-run'));
    expect(backend.callsTo('debugWorkflow')).toEqual([[[{ node: 'threshold', when: 'before' }], false, null]]);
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
    expect(screen.getByTestId('debug-value-threshold-image')).toBeTruthy();

    await fireEvent.click(screen.getByTestId('debug-continue'));
    await waitFor(() => expect(model.debug.active).toBe(false));
    expect(model.running).toBe(false);
    expect(model.debug.paused).toBeNull();
    expect(model.run).not.toBeNull();
    expect(model.bottomTab).toBe('results');
    expect(screen.queryByTestId('debug-controls')).toBeNull();
  });

  it('runs on to a node and shows paused images in the viewer without pinning', async () => {
    const { backend, model } = await ready();
    backend.pauses = [pause(backend, 1, 'threshold', ['load', 'gray']), { ...pause(backend, 2, 'count', ['load', 'gray', 'invert', 'threshold']), reason: 'run_to' }];
    model.focusNode('threshold');
    render(Inspector, { model });
    render(BottomPanel, { model });
    render(Toolbar, { model });
    // No debug run yet: "run to here" starts one that goes to the node.
    await fireEvent.click(screen.getByTestId('run-to-node'));
    await waitFor(() => expect(backend.callsTo('debugWorkflow')).toEqual([[[], false, { node: 'threshold', when: 'before' }]]));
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
    render(Toolbar, { model });
    const run = model.debug.start(true);
    expect(backend.callsTo('debugWorkflow')).toEqual([[[], true, null]]);
    await waitFor(() => expect(model.debug.paused?.node).toBe('load'));
    await model.debug.toggle('count', 'after');
    expect(backend.callsTo('setBreakpoints')).toEqual([[[{ node: 'count', when: 'after' }]]]);
    await fireEvent.click(screen.getByTestId('run-cancel'));
    await run;
    expect(model.debug.active).toBe(false);
    expect(model.running).toBe(false);
  });
});
