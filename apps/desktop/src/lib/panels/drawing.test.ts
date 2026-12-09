// Creating a value by drawing it over an image: the gesture comes from the
// type's catalog entry, every preview is the backend's answer, and the
// finished drawing is applied as one edit, undone as one.
import { beforeAll, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import ImageViewer from './ImageViewer.svelte';
import Inspector from './Inspector.svelte';

beforeAll(registerBuiltins);

async function drawing(unbound = false) {
  const backend = new FakeBackend();
  backend.doc = fixtures.spatialDocument();
  // The rectangle's input without a constant: it can only be drawn.
  if (unbound) delete backend.doc.workflow.nodes.box?.inputs?.value;
  backend.nextRun = fixtures.spatialRun();
  const model = new AppModel(backend);
  await model.init();
  render(Inspector, { model });
  render(ImageViewer, { model });
  await model.runWorkflow();
  await fireEvent.change(screen.getByLabelText('Image output'), { target: { value: 'load:image' } });
  model.select(['box']);
  await fireEvent.click(await screen.findByTestId(unbound ? 'draw-in-image-value' : 'edit-in-image-value'));
  // The 4×4 image is fitted at scale 0.25 at (-0.5, -0.5) in the test.
  const area = screen.getByRole('application');
  const at = (x: number, y: number) => ({ clientX: x / 4 - 0.5, clientY: y / 4 - 0.5, pointerId: 1 });
  return { model, backend, area, at };
}

describe('drawing a value over the image', () => {
  it('drags a rectangle: previews from the backend, one edit when released, undone as one', async () => {
    const { model, backend, area, at } = await drawing();
    expect(model.types.get('std.rectangle')?.creation).toEqual({ kind: 'drag' });
    const before = model.editedValue;
    await fireEvent.click(await screen.findByTestId('draw-tool'));
    await fireEvent.pointerDown(area, at(1, 1));
    await fireEvent.pointerMove(area, at(3, 2));
    await waitFor(() => expect(backend.callsTo('createGeometry').length).toBeGreaterThan(0));
    // Asked in the image's frame, with the points of the drag so far.
    expect(backend.callsTo('createGeometry')[0]).toEqual(['std.rectangle', 'image', [[1, 1], [3, 2]], null]);
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
    await fireEvent.pointerUp(area, at(3, 2));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')[0]?.[0]).toEqual({
      op: 'set_binding',
      node: 'box',
      port: 'value',
      binding: { const: { center: { x: 2, y: 1.5, frame: 'image' }, width: 2, height: 1 } },
    });
    // The tool goes back to navigating; undo is one step.
    await waitFor(() => expect(screen.getByTestId('draw-tool').getAttribute('aria-pressed')).toBe('false'));
    await model.undo();
    expect(backend.callsTo('undo')).toHaveLength(1);
    expect(before).not.toBeNull();
  });

  it('cancels a drawing with Escape and does not apply a drag that did not move', async () => {
    const { backend, area, at } = await drawing();
    await fireEvent.click(await screen.findByTestId('draw-tool'));
    await fireEvent.pointerDown(area, at(1, 1));
    await fireEvent.pointerMove(area, at(3, 3));
    await fireEvent.keyDown(area, { key: 'Escape' });
    await fireEvent.pointerUp(area, at(3, 3));
    await fireEvent.pointerDown(area, at(2, 2));
    await fireEvent.pointerUp(area, at(2, 2));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
  });

  it('shows the backend refusal of a preview instead of applying it', async () => {
    const { backend, area, at } = await drawing();
    backend.create = () => {
      throw { kind: 'overlay', message: 'Width and height are finite numbers and not negative.', diagnostics: [] };
    };
    await fireEvent.click(await screen.findByTestId('draw-tool'));
    await fireEvent.pointerDown(area, at(1, 1));
    await fireEvent.pointerMove(area, at(3, 3));
    await waitFor(() => expect(screen.getByTestId('overlay-editing').textContent).toContain('not negative'));
    await fireEvent.pointerUp(area, at(3, 3));
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
  });

  it('draws a value for an input that has no constant yet', async () => {
    const { model, backend, area, at } = await drawing(true);
    expect(model.editedValue).toBeNull();
    // No complaint that the value is not a constant: it can be drawn.
    expect(screen.getByTestId('overlay-editing').textContent).not.toContain('not a constant');
    await fireEvent.click(screen.getByTestId('draw-tool'));
    await fireEvent.pointerDown(area, at(0, 0));
    await fireEvent.pointerMove(area, at(2, 2));
    await fireEvent.pointerUp(area, at(2, 2));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')[0]?.[0]).toMatchObject({ op: 'set_binding', node: 'box', port: 'value' });
    // A polygon is drawn click by click.
    expect(model.types.get('std.polygon')?.creation).toEqual({ kind: 'clicks', min: 3, max: 10000 });
  });
});
