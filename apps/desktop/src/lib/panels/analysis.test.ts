import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import ImageViewer from '$lib/panels/ImageViewer.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { viewerSnapshots } from '$lib/viewer/probe';
import { FakeBackend, fixtures } from '../../test/fake-backend';

beforeAll(registerBuiltins);

// jsdom lays nothing out: give the viewer a 400 × 400 panel.
const original = { observer: globalThis.ResizeObserver };
beforeEach(() => {
  globalThis.ResizeObserver = class {
    constructor(private readonly callback: () => void) {}
    observe() {
      // Asynchronous, as in a browser.
      queueMicrotask(() => this.callback());
    }
    disconnect() {}
    unobserve() {}
  } as unknown as typeof ResizeObserver;
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => 400 });
  Object.defineProperty(HTMLElement.prototype, 'clientHeight', { configurable: true, get: () => 400 });
});
afterEach(() => {
  globalThis.ResizeObserver = original.observer;
  delete (HTMLElement.prototype as unknown as Record<string, unknown>).clientWidth;
  delete (HTMLElement.prototype as unknown as Record<string, unknown>).clientHeight;
});

async function shown() {
  const backend = new FakeBackend();
  backend.doc = fixtures.spatialDocument();
  backend.nextRun = fixtures.spatialRun();
  const model = new AppModel(backend);
  await model.init();
  const view = render(ImageViewer, { model });
  await model.runWorkflow();
  const viewer = () => viewerSnapshots().find((s) => s.image !== null)!;
  await waitFor(() => expect(viewer()?.ready).toBe(true));
  return { backend, model, viewer, ...view };
}

describe('exploratory analysis in the image viewer', () => {
  it('asks the backend for the histogram of the visible part and shows it', async () => {
    const { backend, viewer, unmount } = await shown();
    expect(backend.callsTo('imageHistogram')).toHaveLength(0);
    await fireEvent.click(screen.getByRole('button', { name: 'Histogram' }));
    await waitFor(() => expect(viewer().analysis.histogram).not.toBeNull());
    // The 4 × 4 image is entirely visible: all of it is counted.
    const [handle, region] = backend.callsTo('imageHistogram').at(-1)!;
    // The image the viewer shows, the one whose pixels it fetched.
    expect(handle).toBe(backend.callsTo('fetchPreview').at(-1)![0]);
    expect(region).toEqual({ x: 0, y: 0, width: 4, height: 4 });
    expect(viewer().analysis.histogram?.pixels).toBe(16);
    expect(screen.getByTestId('histogram-I').textContent).toMatch(/min \d+ max \d+ mean/);
    // Panning half of the image out of the panel counts only what is
    // visible: fitted at the largest scale (64), the image spans 72–328;
    // Shift+← moves it 200 px to the right, so columns 0–1 remain.
    expect(viewer().view).toEqual({ scale: 64, x: 72, y: 72 });
    await fireEvent.keyDown(screen.getByRole('application'), { key: 'ArrowLeft', shiftKey: true });
    await waitFor(() => expect(viewer().ready && viewer().analysis.histogram!.pixels === 8).toBe(true));
    expect(backend.callsTo('imageHistogram').at(-1)![1]).toEqual({ x: 0, y: 0, width: 2, height: 4 });
    unmount();
  });

  it('keeps the readout on the pixel under a still pointer when the view changes', async () => {
    const { viewer, unmount } = await shown();
    const { scale, x, y } = viewer().view;
    const area = screen.getByRole('application');
    await fireEvent.pointerMove(area, { clientX: 3.5 * scale + x, clientY: 1.5 * scale + y, pointerId: 1 });
    await waitFor(() => expect(viewer().sample).toMatchObject({ x: 3, y: 1 }));
    // At 100 % the 4 × 4 image is in the middle of the 400 × 400 panel,
    // away from the pointer: no pixel is under it any more.
    await fireEvent.keyDown(area, { key: '1' });
    await waitFor(() => expect(viewer().view.scale).toBe(1));
    expect(viewer().sample).toBeNull();
    // Fitted again, the pointer is over the same pixel as before.
    await fireEvent.keyDown(area, { key: '0' });
    await waitFor(() => expect(viewer().sample).toMatchObject({ x: 3, y: 1 }));
    unmount();
  });

  it('draws a segment with the profile tool and shows the profile along it', async () => {
    const { backend, viewer, unmount } = await shown();
    await fireEvent.click(screen.getByRole('button', { name: 'Profile tool' }));
    expect(viewer().analysis.tool).toBe('profile');
    const { scale, x, y } = viewer().view;
    const at = (sx: number, sy: number) => ({ clientX: sx * scale + x, clientY: sy * scale + y, pointerId: 1 });
    const area = screen.getByRole('application');
    await fireEvent.pointerDown(area, at(0.5, 1.5));
    expect(viewer().mode).toBe('draw-line');
    expect(viewer().ready).toBe(false);
    await fireEvent.pointerMove(area, at(3.5, 1.5));
    expect(backend.callsTo('imageProfile')).toHaveLength(0);
    await fireEvent.pointerUp(area, at(3.5, 1.5));
    await waitFor(() => expect(viewer().analysis.profile).not.toBeNull());
    const [, from, to] = backend.callsTo('imageProfile').at(-1)!;
    expect(from).toEqual([0.5, 1.5]);
    expect(to).toEqual([3.5, 1.5]);
    expect(viewer().analysis.profile).toMatchObject({ length: 3, samples: 4 });
    expect(screen.getByTestId('profile-caption').textContent!.replace(/\s+/g, ' ')).toContain('in frame image: length 3 px, angle 0°, 4 samples');
    expect(screen.getByTestId('profile-caption').textContent).toContain('uncalibrated');
    // The pointer drew a line: the view did not pan.
    expect(viewer().view).toEqual({ scale, x, y });
    // Escape clears the segment and its profile.
    await fireEvent.keyDown(area, { key: 'Escape' });
    await waitFor(() => expect(viewer().analysis.line).toBeNull());
    expect(viewer().analysis.profile).toBeNull();
    unmount();
  });

  it('reports a backend refusal instead of a chart', async () => {
    const { backend, viewer, unmount } = await shown();
    backend.failures.set('imageProfile', { kind: 'analysis', message: 'the profile would have too many samples', diagnostics: [] });
    await fireEvent.click(screen.getByRole('button', { name: 'Profile tool' }));
    const area = screen.getByRole('application');
    await fireEvent.pointerDown(area, { clientX: 10, clientY: 10, pointerId: 1 });
    await fireEvent.pointerUp(area, { clientX: 300, clientY: 300, pointerId: 1 });
    await waitFor(() => expect(viewer().analysis.error).toContain('too many samples'));
    expect(screen.getByTestId('analysis-error').textContent).toContain('too many samples');
    unmount();
  });
});

describe('picking overlays in the image viewer', () => {
  it('a click on an overlay highlights its layer and selects the node that produced it', async () => {
    const { viewer, model, unmount } = await shown();
    model.toggleOverlay('ring', 'value');
    await waitFor(() => expect(viewer().layers.map((l) => l.key)).toEqual(['ring:value']));
    const { scale, x, y } = viewer().view;
    const at = (sx: number, sy: number) => ({ clientX: sx * scale + x, clientY: sy * scale + y, pointerId: 1 });
    const area = screen.getByRole('application');
    // The ring is a circle of radius 2 about (3, 3): (5, 3) is on it.
    await fireEvent.pointerDown(area, at(5, 3));
    await fireEvent.pointerUp(area, at(5, 3));
    await waitFor(() => expect(viewer().picked).toBe('ring:value'));
    expect(model.selection).toEqual(['ring']);
    // Inside the circle, away from its line, nothing is hit.
    await fireEvent.pointerDown(area, at(3.2, 3.2));
    await fireEvent.pointerUp(area, at(3.2, 3.2));
    await waitFor(() => expect(viewer().picked).toBeNull());
    // A drag pans and picks nothing.
    await fireEvent.pointerDown(area, at(5, 3));
    await fireEvent.pointerMove(area, at(1, 1));
    await fireEvent.pointerUp(area, at(1, 1));
    expect(viewer().picked).toBeNull();
    unmount();
  });
});
