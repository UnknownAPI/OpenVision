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
});
