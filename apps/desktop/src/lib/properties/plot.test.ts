// The plot of an output stays where it is while one reads it: it is asked for
// again when there is another run, not when something else of the document moves.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { beforeAll, expect, it } from 'vitest';
import { registerBuiltins } from '$lib/extensibility/builtins';
import Inspector from '$lib/panels/Inspector.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';

beforeAll(registerBuiltins);

it('a plot being read is not taken away by a change that has nothing to do with it', async () => {
  const backend = new FakeBackend();
  const run = structuredClone(backend.nextRun);
  run.node_outputs.count![0]!.plots = [{ index: 0, label: '' }] as never;
  backend.nextRun = run;
  let asked = 0;
  backend.outputPlot = async () => {
    asked += 1;
    return { title: 'Profile', x_axis: { label: 'x' }, y_axis: { label: 'y' }, series: [{ id: 'gradient', label: 'Gradient', kind: 'line', x: [0, 1, 2], y: [1, 2, 3] }], markers: [], levels: [] } as never;
  };
  const model = new AppModel(backend);
  await model.init();
  await model.runWorkflow();
  model.focusNode('count');
  render(Inspector, { model });
  const port = run.node_outputs.count![0]!.port;
  await fireEvent.click(await screen.findByTestId(`plot-toggle-${port}`));
  const plot = await screen.findByTestId('plot');
  expect(asked).toBe(1);
  // The same document again, as after a node was moved or the file was saved.
  model.doc = JSON.parse(JSON.stringify(model.doc)) as typeof model.doc;
  await new Promise((resolve) => setTimeout(resolve, 30));
  expect(asked).toBe(1);
  expect(screen.getByTestId('plot')).toBe(plot);
  await model.runWorkflow();
  await waitFor(() => expect(asked).toBe(2));
});
