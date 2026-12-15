// The inputs and outputs of a workflow: their order, groups and names, and the
// value a run uses apart from the default the workflow has.
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { expect, it } from 'vitest';
import type { EditCommand } from '$lib/bindings/EditCommand';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { editInterface, manyInputs } from '../../test/interface';
import WorkflowPanel from '../../test/WorkflowViews.svelte';

async function ready() {
  const backend = new FakeBackend();
  manyInputs(backend.doc);
  backend.onEdit = (doc, command) => editInterface(doc, command as EditCommand);
  const model = new AppModel(backend);
  await model.bench.start();
  render(WorkflowPanel, { model });
  return { model, backend, sent: () => backend.callsTo('applyEdit').map(([c]) => c as EditCommand) };
}
const order = () => [...screen.getByTestId('arranged-inputs').querySelectorAll('[data-item]')].map((e) => (e as HTMLElement).dataset.item);

it('shows them as the workflow arranges them, with advanced groups folded', async () => {
  const { backend, model } = await ready();
  expect(order()).toEqual(['image_path', 'recipe', 'part_width', 'part_height', '#Limits', 'width_tolerance', 'height_tolerance', 'max_ratio', '#Edge detection']);
  // A folded group says that something in it is not the default.
  backend.doc = { ...backend.doc, layout: { ...backend.doc.layout, run_inputs: { threshold: 90 } } };
  await model.validate();
  await waitFor(() => expect(screen.getByTestId('input-group-Edge detection').textContent).toContain('advanced · 3 · 1 overridden'));
  await fireEvent.click(screen.getByText('Edge detection'));
  expect(order().slice(-3)).toEqual(['threshold', 'minimum_contrast', 'edge_smoothing']);
});

it('moves one from the keyboard, one change for each step, and keeps the focus on it', async () => {
  const { sent } = await ready();
  const grip = () => screen.getByTestId('move-part_height');
  grip().focus();
  await fireEvent.keyDown(grip(), { key: 'ArrowUp' });
  await waitFor(() => expect(order().slice(0, 4)).toEqual(['image_path', 'recipe', 'part_height', 'part_width']));
  await waitFor(() => expect(document.activeElement).toBe(grip()));
  expect(sent()).toEqual([
    { op: 'arrange_interface', interface: { inputs: [{ members: ['image_path', 'recipe', 'part_height', 'part_width'] }, { title: 'Limits', members: ['width_tolerance', 'height_tolerance', 'max_ratio'] }, { title: 'Edge detection', advanced: true, members: ['threshold', 'minimum_contrast', 'edge_smoothing'] }], outputs: expect.anything() } },
  ]);
  await waitFor(() => expect(screen.getByText('part_height: 3 of 4')).toBeTruthy());
  // With Alt on its name as well, and over a heading into the group below.
  const name = screen.getByTestId('input-about-part_width');
  await fireEvent.keyDown(name, { key: 'ArrowDown', altKey: true });
  await waitFor(() => expect(screen.getByText('part_width: 1 of 4 in Limits')).toBeTruthy());
  // The first one goes no further.
  await fireEvent.keyDown(screen.getByTestId('move-image_path'), { key: 'ArrowUp' });
  expect(sent()).toHaveLength(2);
});

it('moves nothing while one looks for something', async () => {
  await ready();
  await fireEvent.input(screen.getByTestId('find-input'), { target: { value: 'contrast' } });
  expect(order()).toEqual(['#Edge detection', 'minimum_contrast']);
  expect(screen.queryByTestId('move-minimum_contrast')).toBeNull();
});

it('puts one into a new group, and gives it another name', async () => {
  const { sent } = await ready();
  await fireEvent.click(screen.getByTestId('input-about-recipe'));
  const about = () => screen.getByTestId(/^input-definition-/);
  const group = within(about()).getByLabelText('Group of recipe') as HTMLSelectElement;
  expect([...group.options].map((o) => o.textContent)).toEqual(['None', 'Limits', 'Edge detection', 'New group…']);
  await fireEvent.change(group, { target: { value: '\n' } });
  const field = within(about()).getByLabelText('New group for recipe');
  await fireEvent.input(field, { target: { value: 'Report' } });
  await fireEvent.blur(field);
  await waitFor(() => expect(order()).toContain('#Report'));
  const name = screen.getByTestId('input-name-recipe');
  await fireEvent.change(name, { target: { value: 'recipe name' } });
  await waitFor(() => expect(screen.getByTestId('input-definition-recipe_name')).toBeTruthy());
  expect(sent().at(-1)).toEqual({ op: 'rename_workflow_input', id: 'recipe', to: 'recipe_name' });
});

it('makes the value a run uses the default only when a person says so', async () => {
  const { backend, model, sent } = await ready();
  backend.doc = { ...backend.doc, layout: { ...backend.doc.layout, run_inputs: { part_width: 40 } } };
  await model.validate();
  await fireEvent.click(screen.getByTestId('input-about-part_width'));
  await fireEvent.click(await screen.findByTestId('input-settle-part_width'));
  await waitFor(() => expect(backend.callsTo('updateLayout').at(-1)?.[0]).toEqual({ op: 'set_run_input', id: 'part_width', value: null }));
  expect(sent()).toEqual([{ op: 'set_workflow_input', id: 'part_width', input: { type: 'core.float', description: 'Nominal width of the part, in millimetres.', default: 40 } }]);
});

it('publishes a result from here and lets it be described', async () => {
  const { sent } = await ready();
  await fireEvent.click(screen.getByTestId('output-new'));
  await fireEvent.change(screen.getByLabelText('Result to publish'), { target: { value: 'invert.image' } });
  await fireEvent.click(screen.getByText('Add output'));
  await waitFor(() => expect(sent()).toEqual([{ op: 'set_workflow_output', id: 'invert_image', output: { type: 'core.image', source: { node: 'invert', port: 'image' } } }]));
  await fireEvent.click(await screen.findByTestId('output-about-invert_image'));
  await fireEvent.change(screen.getByLabelText('Unit of output invert_image'), { target: { value: 'px' } });
  await waitFor(() => expect(sent().at(-1)).toMatchObject({ op: 'set_workflow_output', output: { unit: 'px' } }));
});
