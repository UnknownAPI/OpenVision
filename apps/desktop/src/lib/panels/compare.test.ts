import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import ImageViewer from '$lib/panels/ImageViewer.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { viewerSnapshots } from '$lib/viewer/probe';
import { runImages } from '$lib/viewer/overlays';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import { FakeBackend, fixtures } from '../../test/fake-backend';

beforeAll(registerBuiltins);

// jsdom lays nothing out: give each viewer a 400 × 400 panel.
const original = globalThis.ResizeObserver;
beforeEach(() => {
  globalThis.ResizeObserver = class {
    constructor(private readonly callback: () => void) {}
    observe() {
      queueMicrotask(() => this.callback());
    }
    disconnect() {}
    unobserve() {}
  } as unknown as typeof ResizeObserver;
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => 400 });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 400 });
});
afterEach(() => {
  globalThis.ResizeObserver = original;
  delete (HTMLElement.prototype as unknown as Record<string, unknown>).clientWidth;
  delete (HTMLElement.prototype as unknown as Record<string, unknown>).clientHeight;
});

async function setUp() {
  const backend = new FakeBackend();
  backend.doc = fixtures.spatialDocument();
  backend.nextRun = fixtures.spatialRun();
  const model = new AppModel(backend);
  await model.init();
  const primary = render(ImageViewer, { model });
  await model.runWorkflow();
  const main = () => viewerSnapshots().find((s) => s.pane === 'primary' && s.image !== null)!;
  await waitFor(() => expect(main()?.ready).toBe(true));
  return { backend, model, main, primary };
}

describe('pinned images', () => {
  it('keeps a pinned image after the next run and shows it on request', async () => {
    const { backend, model, main, primary } = await setUp();
    const shown = main().image!;
    await fireEvent.click(screen.getByRole('button', { name: 'Pin' }));
    await waitFor(() => expect(model.pins).toHaveLength(1));
    expect(backend.callsTo('pinImage')[0]![0]).toBe(shown.handle);
    const pin = model.pins[0]!;
    expect(pin.label).toContain(`${shown.node}.${shown.port}`);
    // A second run keeps the pin, listed apart from the run's images.
    await model.runWorkflow();
    expect(model.pins).toHaveLength(1);
    const list = screen.getByRole('combobox', { name: 'Image output' });
    expect(within(list).getByRole('group', { name: 'Pinned' })).toBeTruthy();
    await fireEvent.change(list, { target: { value: `pin:${pin.info.handle}` } });
    await waitFor(() => expect(main().image?.pinned).toBe(true));
    expect(main().image?.handle).toBe(pin.info.handle);
    // An earlier run's image carries none of this run's overlays, and is not edited.
    expect(main().overlays.run).toBe(0);
    await fireEvent.click(screen.getByRole('button', { name: 'Unpin' }));
    await waitFor(() => expect(model.pins).toHaveLength(0));
    expect(backend.callsTo('unpinImage')[0]![0]).toBe(pin.info.handle);
    await waitFor(() => expect(main().image?.pinned).toBe(false));
    primary.unmount();
  });
});

describe('the part of the image one looks at', () => {
  it('stays after the next run and for the next viewer, until all of it is wanted again', async () => {
    const { model, main, primary } = await setUp();
    const whole = main().view;
    expect(model.imageView).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Zoom out' }));
    const zoomed = main().view;
    expect(zoomed.scale).toBeLessThan(whole.scale);
    await model.runWorkflow();
    await waitFor(() => expect(main()?.ready).toBe(true));
    expect(main().view.scale).toBeCloseTo(zoomed.scale);
    primary.unmount();
    const again = render(ImageViewer, { model });
    await waitFor(() => expect(main()?.ready).toBe(true));
    expect(main().view.scale).toBeCloseTo(zoomed.scale);
    // Offsets are whole device pixels, so less than one apart.
    expect(Math.abs(main().view.x - zoomed.x)).toBeLessThan(1);
    // For an image of another size it says nothing.
    const kept = model.imageView!;
    model.imageView = { ...kept, width: kept.width + 1 };
    again.unmount();
    const other = render(ImageViewer, { model });
    await waitFor(() => expect(main()?.ready).toBe(true));
    expect(main().view.scale).toBeCloseTo(whole.scale);
    await fireEvent.click(screen.getByRole('button', { name: 'Fit' }));
    expect(model.imageView).toBeNull();
    other.unmount();
  });
});

describe('comparing images', () => {
  it('shows a second pane whose view follows the first for images of the same geometry', async () => {
    const { model, main, primary } = await setUp();
    await fireEvent.click(screen.getByRole('button', { name: 'Compare' }));
    expect(model.comparing).toBe(true);
    const second = render(ImageViewer, { model, pane: 'compare' });
    const other = () => viewerSnapshots().find((s) => s.pane === 'compare' && s.image !== null)!;
    await waitFor(() => expect(other()?.ready).toBe(true));
    // Both show the same image: the same geometry, so panning one moves both.
    const [first] = screen.getAllByRole('application');
    await fireEvent.keyDown(first!, { key: 'ArrowLeft' });
    await waitFor(() => expect(other().view).toEqual(main().view));
    expect(main().view.x).toBe(72 + 40);
    // Unlinked, the panes move independently.
    await fireEvent.click(screen.getByRole('button', { name: 'Link views' }));
    expect(model.syncViews).toBe(false);
    await fireEvent.keyDown(first!, { key: 'ArrowLeft' });
    await waitFor(() => expect(main().view.x).toBe(72 + 80));
    expect(other().view.x).toBe(72 + 40);
    // The second pane edits nothing and closes the comparison.
    expect(within(second.container).queryByRole('button', { name: 'Compare' })).toBeNull();
    await fireEvent.click(within(second.container).getByRole('button', { name: 'Close comparison' }));
    expect(model.comparing).toBe(false);
    second.unmount();
    primary.unmount();
  });
});

describe('spatially linked views', () => {
  /** The main pane shows the nested image of the spatial run (handle 2), changed by `change`; the comparison the top-level one (handle 1). */
  async function withSecond(change: (info: ImageInfo) => void) {
    const backend = new FakeBackend();
    backend.doc = fixtures.spatialDocument();
    const run = fixtures.spatialRun();
    for (const output of run.nested_outputs['call/0/load'] ?? []) if (output.image) change(output.image);
    backend.nextRun = run;
    const model = new AppModel(backend);
    await model.init();
    const primary = render(ImageViewer, { model });
    await model.runWorkflow();
    const main = () => viewerSnapshots().find((s) => s.pane === 'primary' && s.image !== null)!;
    await waitFor(() => expect(main()?.ready).toBe(true));
    model.comparing = true;
    expect(main().image?.handle).toBe(2);
    model.compareKey = runImages(model.run).find((e) => e.path === 'load')!.key;
    const second = render(ImageViewer, { model, pane: 'compare' });
    const other = () => viewerSnapshots().find((s) => s.pane === 'compare' && s.image !== null)!;
    await waitFor(() => expect(other()?.image?.handle).toBe(1));
    await waitFor(() => expect(other().ready).toBe(true));
    return { backend, model, main, other, primary, second };
  }

  it('follows a resized image of the same acquisition at the same spatial scale', async () => {
    // The main pane's image is the other at half resolution.
    const { model, main, other, primary, second } = await withSecond((info) => {
      info.width = 2;
      info.height = 2;
      info.to_frame = { a: 2, b: 0, c: 0, d: 2, tx: 0, ty: 0 };
      info.to_source = { a: 2, b: 0, c: 0, d: 2, tx: 0, ty: 0 };
    });
    await waitFor(() => expect(other().link?.kind).toBe('same_acquisition'));
    expect(other().link).toMatchObject({ exact: true, following: true, pixelGrid: false });
    const [first] = screen.getAllByRole('application');
    await fireEvent.keyDown(first!, { key: 'ArrowLeft' });
    // Zoom is spatial: the full-size image is shown at half the screen pixels
    // per pixel, and the same point of the part is at the centre of both views.
    await waitFor(() => expect(other().view.scale).toBeCloseTo(main().view.scale / 2));
    const centre = (s: ReturnType<typeof main>) => [(200 - s.view.x) / s.view.scale, (200 - s.view.y) / s.view.scale];
    const [mx, my] = centre(main());
    const [ox, oy] = centre(other());
    expect(ox).toBeCloseTo(mx! * 2);
    expect(oy).toBeCloseTo(my! * 2);
    // The pointer over the first pane is a crosshair in the second, mapped.
    await fireEvent.pointerMove(first!, { clientX: main().view.x + 1.5 * main().view.scale, clientY: main().view.y + 1 * main().view.scale });
    await waitFor(() => expect(other().crosshair?.image[0]).toBeCloseTo(3));
    expect(other().crosshair?.image[1]).toBeCloseTo(2);
    expect(screen.getByTestId('link-status').textContent).toContain('Linked (same acquisition)');
    expect(model.alignPixels).toBe(false);
    second.unmount();
    primary.unmount();
  });

  it('does not pretend that different acquisitions are registered', async () => {
    const { model, main, other, primary, second } = await withSecond((info) => {
      info.source = 42;
    });
    await waitFor(() => expect(other().link?.problem).toBe('images-not-registered'));
    expect(other().link?.following).toBe(false);
    const status = screen.getByTestId('link-status');
    expect(status.dataset.code).toBe('images-not-registered');
    expect(status.textContent).toContain('Not linked');
    const before = { ...other().view };
    const [first] = screen.getAllByRole('application');
    await fireEvent.keyDown(first!, { key: 'ArrowLeft' });
    await waitFor(() => expect(main().view.x).not.toBe(before.x));
    expect(other().view).toEqual(before);
    // On request, aligned by pixel position, and said so.
    await fireEvent.click(within(status).getByRole('button', { name: 'Align by pixel' }));
    expect(model.alignPixels).toBe(true);
    await fireEvent.keyDown(first!, { key: 'ArrowLeft' });
    await waitFor(() => expect(other().view).toEqual(main().view));
    expect(other().link).toMatchObject({ following: true, pixelGrid: true });
    expect(screen.getByTestId('link-status').textContent).toContain('not registered');
    second.unmount();
    primary.unmount();
  });

  const pose = (x: number) => ({ from: 'bracket', to: 'image', x, y: 100, angle: 0, scale: 1, source: 7 });
  const match = (index: number) => ({ node: 'find', port: 'matches', index, placement: pose(120 + 260 * index) });
  const shift = (tx: number) => ({ a: 1, b: 0, c: 0, d: 1, tx, ty: 62 });

  it('lets the person choose among matches that relate the images differently, and follows the chosen one', async () => {
    const { backend, model, other, primary, second } = await withSecond((info) => {
      info.source = 42;
    });
    backend.defaultRelation = {
      kind: 'unrelated',
      a_to_b: null,
      view: null,
      problem: { code: 'ambiguous-placement', message: '2 poses of the last run relate these images differently: choose one' },
      candidates: [match(0), match(1)],
    };
    // A pose the run does not have is dropped, and the default asked for again.
    model.linkThrough = { node: 'gone', port: 'pose' };
    await waitFor(() => expect(model.linkThrough).toBeNull());
    backend.placedRelation = {
      kind: 'placed',
      a_to_b: shift(342),
      view: { scale: 1, rotation_degrees: 0, exact: true, approximation: null },
      problem: null,
      via: match(1),
      candidates: [match(0), match(1)],
    };
    await waitFor(() => expect(other().link?.problem).toBe('ambiguous-placement'));
    expect(other().link).toMatchObject({ following: false, via: null, choices: ['find.matches[0]', 'find.matches[1]'] });
    const status = screen.getByTestId('link-status');
    expect(status.textContent).toContain('Not linked');
    const choice = within(status).getByRole('combobox', { name: 'Relate the images through' });
    await fireEvent.change(choice, { target: { value: 'find.matches[1]' } });
    expect(model.linkThrough).toEqual({ node: 'find', port: 'matches', index: 1 });
    await waitFor(() => expect(other().link?.via).toBe('find.matches[1]'));
    expect(backend.callsTo('relateImages').some((call) => (call[2] as { index?: number } | undefined)?.index === 1)).toBe(true);
    expect(other().link).toMatchObject({ kind: 'placed', following: true, exact: true });
    expect(screen.getByTestId('link-status').textContent).toContain('Linked (through find.matches[1])');
    second.unmount();
    primary.unmount();
  });
});

describe('raster overlays', () => {
  it('draws a raster below its layer, lists one that was not stored and reads the value under the pointer', async () => {
    const backend = new FakeBackend();
    backend.doc = fixtures.spatialDocument();
    const run = fixtures.spatialRun();
    const mask = {
      values: 1,
      display: 1,
      kind: 'mask' as const,
      width: 4,
      height: 4,
      format: 'gray8' as const,
      to_frame: { a: 1, b: 0, c: 0, d: 1, tx: 0, ty: 0 },
      source: 1,
      color_map: { kind: 'single' as const, color: [255, 0, 0, 255] as [number, number, number, number] },
      range: null,
      opacity: 0.5,
      interpolation: 'nearest' as const,
      problem: null,
    };
    const refused = { ...mask, values: null, display: null, problem: 'raster-overlay-limit: a run shows at most 32 raster overlays' };
    run.node_outputs['box']![0]!.overlays = [{ frame: 'image', shapes: [], rasters: [mask, refused] }];
    backend.nextRun = run;
    backend.fakeValues.set('1:1:2', [255]);
    const model = new AppModel(backend);
    await model.init();
    const viewer = render(ImageViewer, { model });
    await model.runWorkflow();
    const main = () => viewerSnapshots().find((s) => s.pane === 'primary' && s.image !== null)!;
    await waitFor(() => expect(main()?.ready).toBe(true));
    model.toggleOverlay('box', 'center');
    await waitFor(() => expect(main().rasters.drawn).toEqual([{ key: 'box:center', kind: 'mask', display: 1, values: 1, loaded: true }]));
    expect(main().rasters.problems).toEqual([{ key: 'box:center', problem: refused.problem }]);
    expect(screen.getByTestId('raster-problems').textContent).toContain('1 raster overlay(s) not shown');
    // The pointer over pixel (1, 2) reads the raster's exact value there.
    const [area] = screen.getAllByRole('application');
    const s = main();
    await fireEvent.pointerMove(area!, { clientX: s.view.x + 1.5 * s.view.scale, clientY: s.view.y + 2.5 * s.view.scale });
    await waitFor(() => expect(main().rasters.sample).toEqual({ key: 'box:center', x: 1, y: 2, text: '255 (inside)' }));
    expect(screen.getByTestId('raster-value').textContent).toContain('255 (inside)');
    // Hidden with its layer.
    model.toggleOverlay('box', 'center');
    await waitFor(() => expect(main().rasters.drawn).toEqual([]));
    viewer.unmount();
  });
});

describe('a maximised viewer', () => {
  it('comes and goes with F or its button, and leaves Escape to the window', async () => {
    const { model, primary } = await setUp();
    const canvas = primary.container.querySelector('[role="application"]')!;
    await fireEvent.keyDown(canvas, { key: 'f' });
    expect(model.viewerMaximised).toBe(true);
    // Nothing here takes it, so it goes on to the window (App.svelte).
    expect(await fireEvent.keyDown(canvas, { key: 'Escape' })).toBe(true);
    await fireEvent.click(screen.getByTestId('viewer-maximise'));
    expect(model.viewerMaximised).toBe(false);
  });
});
