import { beforeAll, describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import ImageViewer from './ImageViewer.svelte';
import Inspector from './Inspector.svelte';
import VariablesSection from './VariablesSection.svelte';

beforeAll(registerBuiltins);

async function spatial() {
  const backend = new FakeBackend();
  backend.doc = fixtures.spatialDocument();
  backend.nextRun = fixtures.spatialRun();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('spatial values in the image viewer', () => {
  it('offers images of subgraph runs and draws overlays of the selected node in the image frame', async () => {
    const { model } = await spatial();
    render(ImageViewer, { model });
    await model.runWorkflow();
    const select = screen.getByLabelText('Image output') as HTMLSelectElement;
    expect([...select.options].map((o) => o.value).sort()).toEqual(['call/0/load:image', 'load:image']);
    await fireEvent.change(select, { target: { value: 'load:image' } });
    expect(screen.queryByTestId('overlay-count')).toBeNull();

    model.select(['ring']);
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('1 overlays'));
    // A value in another frame is not drawn, and the viewer says why.
    model.select(['part']);
    await waitFor(() => expect(screen.getByTestId('overlay-hidden').textContent).toContain('frame part ≠ image'));
    expect(screen.queryByTestId('overlay-count')).toBeNull();
    // The nested image can be shown, and its run's values drawn over it.
    await fireEvent.change(select, { target: { value: 'call/0/load:image' } });
    model.toggleOverlay('call/0/spot', 'value');
    model.select([]);
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('1 overlays'));
  });

  it('shows the outputs of the subgraph run the canvas shows, with their images and overlays', async () => {
    const { model } = await spatial();
    render(Inspector, { model });
    await model.runWorkflow();
    model.enterSubgraph('inner', 'call');
    expect(model.pathOf('spot')).toBe('call/0/spot');
    model.select(['spot']);
    const toggle = await screen.findByTestId('overlay-toggle-value');
    await fireEvent.click(toggle);
    expect(model.shownOverlays).toEqual(['call/0/spot:value']);
    model.select(['load']);
    await fireEvent.click(await screen.findByRole('button', { name: /View/ }));
    expect(model.imageSelection).toEqual({ node: 'call/0/load', port: 'image' });
  });

  it('edits a rectangle by dragging a handle: one edit, undone as one', async () => {
    const { model, backend } = await spatial();
    const answers = fixtures.spatialHandles();
    render(Inspector, { model });
    render(ImageViewer, { model });
    await model.runWorkflow();
    model.select(['box']);
    await fireEvent.click(await screen.findByTestId('edit-in-image-value'));
    expect(model.editTarget).toMatchObject({ node: 'box', port: 'value', type: 'std.rectangle' });
    const constant = model.editedValue;
    backend.overlays.set(JSON.stringify(constant), answers.overlays);
    backend.moves.set(JSON.stringify([constant, 'corner']), answers.moved);
    backend.overlays.set(JSON.stringify(answers.moved), answers.moved_overlays);
    // The viewer asks the backend how the constant is drawn.
    model.editInImage(null);
    model.editInImage('box', 'value', 'std.rectangle');
    await waitFor(() => expect(screen.getByTestId('overlay-editing').textContent).toContain('box.value'));
    await waitFor(() => expect(backend.callsTo('literalOverlays').length).toBeGreaterThan(0));

    // The panel has no size in the test: the 4×4 image is fitted at scale
    // 0.25 at (-0.5, -0.5), so frame point (x, y) is at screen (x/4 - ½, y/4 - ½).
    const area = screen.getByRole('application');
    const at = (x: number, y: number) => ({ clientX: x / 4 - 0.5, clientY: y / 4 - 0.5, pointerId: 1 });
    // The run's overlay of the selected node, and the edited constant's.
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('2 overlays'));
    await fireEvent.pointerDown(area, at(6, 4));
    await fireEvent.pointerMove(area, at(answers.x, answers.y));
    await waitFor(() => expect(backend.callsTo('moveHandle')).toHaveLength(1));
    const [type, literal, handle, x, y] = backend.callsTo('moveHandle')[0] ?? [];
    expect([type, literal, handle, x, y]).toEqual(['std.rectangle', constant, 'corner', answers.x, answers.y]);
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
    await fireEvent.pointerUp(area, at(answers.x, answers.y));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')[0]?.[0]).toEqual({
      op: 'set_binding',
      node: 'box',
      port: 'value',
      binding: { const: answers.moved },
    });
    await model.undo();
    expect(backend.callsTo('undo')).toHaveLength(1);
  });

  it('moves a shape without a handle for all of it by its outline, and takes a vertex out with Delete', async () => {
    const { model, backend } = await spatial();
    render(ImageViewer, { model });
    await model.runWorkflow();
    const points: [number, number][] = [[40, 40], [400, 40], [400, 400], [40, 400]];
    const drawn = (by: number) => [
      { frame: 'image', shapes: [{ kind: 'polyline', points: points.map(([x, y]) => [x + by, y]), closed: true }], handles: points.map(([x, y], i) => ({ id: `v${i}`, name: `Vertex ${i}`, x: x + by, y, role: 'vertex' })) },
    ];
    backend.literalOverlays = ((_type: unknown, literal: unknown) => Promise.resolve(drawn(literal === 'moved' ? 8 : 0))) as never;
    backend.shift = () => 'moved' as never;
    backend.without = () => 'less' as never;
    model.editInImage('box', 'value', 'std.polygon');
    await waitFor(() => expect(screen.getByTestId('overlay-editing').textContent).toContain('box.value'));
    const area = screen.getByRole('application');
    const at = (x: number, y: number) => ({ clientX: x / 4 - 0.5, clientY: y / 4 - 0.5, pointerId: 1 });
    await waitFor(() => expect(screen.getByTestId('overlay-count')).toBeTruthy());

    // The middle of its upper edge, far from every handle.
    await fireEvent.pointerDown(area, at(220, 40));
    await fireEvent.pointerMove(area, at(228, 60));
    await waitFor(() => expect(backend.callsTo('moveShape')).toHaveLength(1));
    expect(backend.callsTo('moveShape')[0]?.slice(2, 4)).toEqual([[220, 40], [228, 60]]);
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
    await fireEvent.pointerUp(area, at(228, 60));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')[0]?.[0]).toMatchObject({ op: 'set_binding', binding: { const: 'moved' } });
    expect(backend.callsTo('moveHandle')).toHaveLength(0);

    await fireEvent.pointerDown(area, at(400, 400));
    await fireEvent.pointerUp(area, at(400, 400));
    await waitFor(() => expect(screen.getByTestId('handle-remove')).toBeTruthy());
    const outside = vi.fn();
    window.addEventListener('keydown', outside);
    await fireEvent.keyDown(area, { key: 'Delete' });
    window.removeEventListener('keydown', outside);
    expect(outside, 'the graph does not remove the node of the value').not.toHaveBeenCalled();
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(2));
    expect(backend.callsTo('removeHandle')[0]?.[2]).toBe('v2');
    expect(backend.callsTo('applyEdit')[1]?.[0]).toMatchObject({ op: 'set_binding', binding: { const: 'less' } });
    // The corner after it is chosen: pressing again takes that one.
    await waitFor(() => expect(screen.getByTestId('handle-remove')).toBeTruthy());
    await fireEvent.keyDown(area, { key: 'Delete' });
    await waitFor(() => expect(backend.callsTo('removeHandle')).toHaveLength(2));
    // With nothing chosen it takes nothing, here or in the graph.
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(3));
    await fireEvent.keyDown(area, { key: 'Escape' });
    window.addEventListener('keydown', outside);
    await fireEvent.keyDown(area, { key: 'Delete' });
    window.removeEventListener('keydown', outside);
    expect(outside).not.toHaveBeenCalled();
    expect(backend.callsTo('removeHandle')).toHaveLength(2);
  });

  it('chooses its handles one after another with the keyboard', async () => {
    const { model, backend } = await spatial();
    render(ImageViewer, { model });
    await model.runWorkflow();
    const handles = ['a', 'b', 'c'].map((id, i) => ({ id, name: id, x: 100 + 50 * i, y: 100, role: 'vertex' }));
    backend.literalOverlays = (() => Promise.resolve([{ frame: 'image', shapes: [{ kind: 'point', x: 1, y: 1 }], handles }])) as never;
    model.editInImage('box', 'value', 'std.point2d');
    const area = screen.getByRole('application');
    await waitFor(() => expect(screen.getByTestId('overlay-count')).toBeTruthy());
    const chosen = () => (screen.queryByTestId('handle-x') as HTMLInputElement | null)?.value ?? null;
    await fireEvent.keyDown(area, { key: ']' });
    await waitFor(() => expect(chosen()).toBe('100'));
    await fireEvent.keyDown(area, { key: ']' });
    await waitFor(() => expect(chosen()).toBe('150'));
    for (let i = 0; i < 2; i++) await fireEvent.keyDown(area, { key: '[' });
    await waitFor(() => expect(chosen()).toBe('200'));
  });

  it('applies what the arrow keys moved as one change once they rest', async () => {
    const { model, backend } = await spatial();
    render(ImageViewer, { model });
    await model.runWorkflow();
    backend.literalOverlays = (() =>
      Promise.resolve([{ frame: 'image', shapes: [{ kind: 'point', x: 200, y: 200 }], handles: [{ id: 'p', name: 'Point', x: 200, y: 200, role: 'move' }] }])) as never;
    const move = backend.moveHandle;
    backend.moveHandle = ((...args: Parameters<typeof move>) => move(...args).catch(() => `at ${args[3]}, ${args[4]}`)) as never;
    model.editInImage('box', 'value', 'std.point2d');
    const area = screen.getByRole('application');
    const at = { clientX: 200 / 4 - 0.5, clientY: 200 / 4 - 0.5, pointerId: 1 };
    await waitFor(() => expect(screen.getByTestId('overlay-count')).toBeTruthy());
    await fireEvent.pointerDown(area, at);
    await fireEvent.pointerUp(area, at);
    for (let i = 0; i < 4; i++) await fireEvent.keyDown(area, { key: 'ArrowRight' });
    await fireEvent.keyDown(area, { key: 'ArrowUp', shiftKey: true });
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('moveHandle').at(-1)?.slice(2, 5)).toEqual(['p', 204, 190]);
    expect(backend.callsTo('applyEdit')[0]?.[0]).toMatchObject({ binding: { const: 'at 204, 190' } });
    // Given up, nothing is applied.
    await fireEvent.keyDown(area, { key: 'ArrowRight' });
    await fireEvent.keyDown(area, { key: 'Escape' });
    await new Promise((done) => setTimeout(done, 450));
    expect(backend.callsTo('applyEdit')).toHaveLength(1);

    // Let go of before the answer to the last place: that place is applied, not the one before it.
    await fireEvent.pointerDown(area, at);
    for (const by of [2, 4, 9]) await fireEvent.pointerMove(area, { ...at, clientX: at.clientX + by });
    await fireEvent.pointerUp(area, { ...at, clientX: at.clientX + 9 });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(2));
    expect(backend.callsTo('applyEdit')[1]?.[0]).toMatchObject({ binding: { const: 'at 236, 200' } });
  });

  it('edits a rectangle variable by dragging a handle: one set_variable, undone as one', async () => {
    const { model, backend } = await spatial();
    const answers = fixtures.spatialHandles();
    render(VariablesSection, { model });
    render(ImageViewer, { model });
    await model.runWorkflow();
    const declared = model.current?.variables?.roi;
    expect(declared?.value).toEqual(answers.literal);
    backend.overlays.set(JSON.stringify(answers.literal), answers.overlays);
    backend.moves.set(JSON.stringify([answers.literal, 'corner']), answers.moved);
    backend.overlays.set(JSON.stringify(answers.moved), answers.moved_overlays);
    await fireEvent.click(await screen.findByTestId('edit-variable-in-image-roi'));
    expect(model.editTarget).toMatchObject({ kind: 'variable', id: 'roi', type: 'std.rectangle' });
    await waitFor(() => expect(screen.getByTestId('overlay-editing').textContent).toContain('variable roi'));
    await waitFor(() => expect(backend.callsTo('literalOverlays').length).toBeGreaterThan(0));

    const area = screen.getByRole('application');
    const at = (x: number, y: number) => ({ clientX: x / 4 - 0.5, clientY: y / 4 - 0.5, pointerId: 1 });
    await waitFor(() => expect(screen.getByTestId('overlay-count')).toBeTruthy());
    await fireEvent.pointerDown(area, at(6, 4));
    await fireEvent.pointerMove(area, at(answers.x, answers.y));
    await waitFor(() => expect(backend.callsTo('moveHandle')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')).toHaveLength(0);
    await fireEvent.pointerUp(area, at(answers.x, answers.y));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')[0]?.[0]).toEqual({
      op: 'set_variable',
      id: 'roi',
      variable: { ...declared, value: answers.moved },
    });
    await model.undo();
    expect(backend.callsTo('undo')).toHaveLength(1);
  });

  it('edits a part-frame variable over the image through the fixture the run found', async () => {
    const { model, backend } = await spatial();
    const answers = fixtures.spatialHandles();
    render(VariablesSection, { model });
    render(ImageViewer, { model });
    await model.runWorkflow();
    const declared = model.current?.variables?.roi;
    const fixture = { from: 'part', to: 'image', x: 2, y: 1, angle: 0, scale: 1, source: 5 };
    // In its own frame the value is not drawn over this image…
    const inPart = answers.overlays.map((overlay) => ({ ...overlay, frame: 'part' }));
    backend.overlays.set(JSON.stringify(answers.literal), inPart);
    // …through the fixture it is, and the backend moves it in its frame.
    backend.placedOverlays.set(JSON.stringify([answers.literal, fixture]), answers.overlays);
    backend.placedOverlays.set(JSON.stringify([answers.moved, fixture]), answers.moved_overlays);
    backend.moves.set(JSON.stringify([answers.literal, 'corner']), answers.moved);
    backend.placements.set('part', [
      { node: 'locate', port: 'fixture', placement: fixture },
      {
        node: 'old',
        port: 'fixture',
        placement: { ...fixture, source: 9 },
        problem: { severity: 'error', code: 'stale-fixture', message: 'stale', location: { kind: 'workflow' } },
      },
    ] as never);
    await fireEvent.click(await screen.findByTestId('edit-variable-in-image-roi'));
    await waitFor(() => expect(screen.getByTestId('overlay-placement').textContent).toContain('through locate.fixture'));
    expect(screen.getByTestId('overlay-placement').textContent).toContain('part→image: (2, 1) 0° ×1');
    expect(backend.callsTo('placementsFor')[0]?.[1]).toBe('part');

    const area = screen.getByRole('application');
    const at = (x: number, y: number) => ({ clientX: x / 4 - 0.5, clientY: y / 4 - 0.5, pointerId: 1 });
    await waitFor(() => expect(screen.getByTestId('overlay-count')).toBeTruthy());
    await fireEvent.pointerDown(area, at(6, 4));
    await fireEvent.pointerMove(area, at(answers.x, answers.y));
    await waitFor(() => expect(backend.callsTo('moveHandle')).toHaveLength(1));
    // The pointer goes to the backend in image coordinates with the
    // placement; the backend maps it back into the part frame.
    expect(backend.callsTo('moveHandle')[0]?.[5]).toEqual(fixture);
    await fireEvent.pointerUp(area, at(answers.x, answers.y));
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    expect(backend.callsTo('applyEdit')[0]?.[0]).toEqual({
      op: 'set_variable',
      id: 'roi',
      variable: { ...declared, value: answers.moved },
    });
  });

  it('names the placements it cannot choose between or use', async () => {
    const { model, backend } = await spatial();
    const answers = fixtures.spatialHandles();
    render(VariablesSection, { model });
    render(ImageViewer, { model });
    await model.runWorkflow();
    const fixture = { from: 'part', to: 'image', x: 2, y: 1, angle: 0, scale: 1 };
    backend.overlays.set(
      JSON.stringify(answers.literal),
      answers.overlays.map((overlay) => ({ ...overlay, frame: 'part' })),
    );
    backend.placedOverlays.set(JSON.stringify([answers.literal, fixture]), answers.overlays);
    backend.placements.set('part', [
      { node: 'a', port: 'fixture', placement: fixture },
      { node: 'b', port: 'pose', placement: { ...fixture, x: 9 } },
    ]);
    await fireEvent.click(await screen.findByTestId('edit-variable-in-image-roi'));
    await waitFor(() => expect(screen.getByTestId('overlay-placement').textContent).toContain('choose a placement of frame part in image'));
    expect(screen.queryByTestId('overlay-count')).toBeNull();
    const choice = screen.getByTestId('placement-choice') as HTMLSelectElement;
    await fireEvent.change(choice, { target: { value: 'a.fixture' } });
    await waitFor(() => expect(screen.getByTestId('overlay-placement').textContent).toContain('through a.fixture'));
    await waitFor(() => expect(screen.getByTestId('overlay-count')).toBeTruthy());
  });
});
