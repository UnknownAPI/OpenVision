import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import ImageViewer from '$lib/panels/ImageViewer.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { viewerSnapshots } from '$lib/viewer/probe';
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
