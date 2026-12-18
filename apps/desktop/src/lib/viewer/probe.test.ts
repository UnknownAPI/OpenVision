import { beforeAll, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import ImageViewer from '$lib/panels/ImageViewer.svelte';
import Inspector from '$lib/panels/Inspector.svelte';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import {
  installTestInterface,
  registerViewerProbe,
  TEST_INTERFACE,
  viewerSnapshots,
  type TestInterface,
  type ViewerSnapshot,
} from './probe';

beforeAll(registerBuiltins);

const blank = (id: string): ViewerSnapshot => ({
  id,
  pane: 'primary',
  ready: false,
  drawn: false,
  paints: 0,
  link: null,
  crosshair: null,
  rasters: { drawn: [], problems: [], sample: null },
  image: null,
  raster: null,
  area: null,
  devicePixelRatio: 1,
  canvas: null,
  view: { scale: 1, x: 0, y: 0 },
  mode: 'idle',
  editing: null,
  handles: [],
  overlays: { run: 0, edited: 0, hiddenFrames: [], assistantPointed: 0, assistantProposed: 0 },
  focus: null,
  layers: [],
  picked: null,
  pickedAll: [],
  instance: null,
  wheels: { received: 0, applied: 0 },
  viewLog: [],
  overview: null,
  tiles: { level: null, cached: 0, bytes: 0, budget: 0, pending: 0, errors: 0 },
  sample: null,
  measurements: { items: [], selected: null, drawing: false, unit: null, calibration: null, canUndo: false, canRedo: false },
  analysis: { tool: 'navigate', line: null, histogram: null, profile: null, error: null },
});

describe('the viewer test interface', () => {
  it('hands out copies, so a reader cannot change a viewer', () => {
    const state = blank('a');
    const remove = registerViewerProbe('a', () => state);
    const [copy] = viewerSnapshots().filter((s) => s.id === 'a');
    copy!.view.scale = 99;
    copy!.handles.push({
      id: 'x',
      name: 'x',
      role: null,
      x: 0,
      y: 0,
      screen: { x: 0, y: 0 },
    });
    expect(state.view.scale).toBe(1);
    expect(state.handles).toEqual([]);
    remove();
    expect(viewerSnapshots().some((s) => s.id === 'a')).toBe(false);
  });

  it('is installed read-only, once, and offers nothing but snapshots', () => {
    const target: Record<string, unknown> = {};
    installTestInterface(target);
    const api = target[TEST_INTERFACE] as TestInterface;
    expect(Object.keys(api).sort()).toEqual(['version', 'viewers']);
    expect(Object.isFrozen(api)).toBe(true);
    expect(() => {
      target[TEST_INTERFACE] = {};
    }).toThrow();
    installTestInterface(target);
    expect(target[TEST_INTERFACE]).toBe(api);
  });

  it('is installed only when the backend enables it', async () => {
    const off = new FakeBackend();
    await new AppModel(off).init();
    expect(Object.prototype.hasOwnProperty.call(window, TEST_INTERFACE)).toBe(false);
    const on = new FakeBackend();
    on.testInterfaceEnabled = true;
    await new AppModel(on).init();
    expect((window as unknown as Record<string, TestInterface>)[TEST_INTERFACE]?.version).toBe(1);
  });

  it('reports the edited value, its handles where they are drawn and the interaction in progress', async () => {
    const backend = new FakeBackend();
    backend.doc = fixtures.spatialDocument();
    backend.nextRun = fixtures.spatialRun();
    const model = new AppModel(backend);
    await model.init();
    const answers = fixtures.spatialHandles();
    render(Inspector, { model });
    render(ImageViewer, { model });
    await model.runWorkflow();
    model.select(['box']);
    await fireEvent.click(await screen.findByTestId('edit-in-image-value'));
    backend.overlays.set(JSON.stringify(model.editedValue), answers.overlays);
    backend.moves.set(JSON.stringify([model.editedValue, 'corner']), answers.moved);
    backend.overlays.set(JSON.stringify(answers.moved), answers.moved_overlays);
    model.editInImage(null);
    model.editInImage('box', 'value', 'std.rectangle');

    const viewer = () => viewerSnapshots().find((s) => s.editing !== null);
    await waitFor(() => expect(viewer()?.ready && viewer()!.handles.length > 0).toBe(true));
    const shown = viewer()!;
    expect(shown.editing).toMatchObject({
      label: 'box.value',
      placement: null,
      error: null,
    });
    expect(shown.image).toMatchObject({ frame: 'image', width: 4, height: 4 });
    // jsdom has no 2D canvas: nothing is painted, and the snapshot says so.
    expect(shown.drawn).toBe(false);
    expect(shown.mode).toBe('idle');
    // The handles are where the viewer's own mapping puts them: the 4×4
    // image fitted at scale 0.25 at (-0.5, -0.5) in a panel without size.
    const corner = shown.handles.find((h) => h.id === 'corner')!;
    const expected = answers.overlays.flatMap((o) => o.handles ?? []).find((h) => h.id === 'corner')!;
    expect([corner.x, corner.y]).toEqual([expected.x, expected.y]);
    expect(corner.screen).toEqual({
      x: expected.x / 4 - 0.5,
      y: expected.y / 4 - 0.5,
    });

    // Pressing on the reported position grabs that handle.
    const area = screen.getByRole('application');
    await fireEvent.pointerDown(area, {
      clientX: corner.screen.x,
      clientY: corner.screen.y,
      pointerId: 1,
    });
    expect(viewer()?.mode).toBe('drag-handle');
    expect(viewer()?.ready).toBe(false);
    await fireEvent.pointerMove(area, {
      clientX: answers.x / 4 - 0.5,
      clientY: answers.y / 4 - 0.5,
      pointerId: 1,
    });
    await fireEvent.pointerUp(area, {
      clientX: answers.x / 4 - 0.5,
      clientY: answers.y / 4 - 0.5,
      pointerId: 1,
    });
    await waitFor(() => expect(backend.callsTo('applyEdit')).toHaveLength(1));
    await waitFor(() => expect(viewer()?.ready).toBe(true));
    expect(viewer()?.mode).toBe('idle');
  });

  it('follows a change of the device-pixel ratio', async () => {
    const listeners: (() => void)[] = [];
    const original = window.matchMedia;
    window.matchMedia = ((query: string) => ({
      media: query,
      matches: true,
      addEventListener: (_: string, listener: () => void) => listeners.push(listener),
      removeEventListener: () => undefined,
    })) as unknown as typeof window.matchMedia;
    try {
      const backend = new FakeBackend();
      backend.doc = fixtures.spatialDocument();
      backend.nextRun = fixtures.spatialRun();
      const model = new AppModel(backend);
      await model.init();
      const { unmount } = render(ImageViewer, { model });
      await model.runWorkflow();
      const viewer = () => viewerSnapshots().find((s) => s.image !== null);
      await waitFor(() => expect(viewer()?.devicePixelRatio).toBe(1));
      Object.defineProperty(window, 'devicePixelRatio', {
        value: 2,
        configurable: true,
      });
      listeners.forEach((listener) => listener());
      await waitFor(() => expect(viewer()?.devicePixelRatio).toBe(2));
      unmount();
    } finally {
      window.matchMedia = original;
      Object.defineProperty(window, 'devicePixelRatio', {
        value: 1,
        configurable: true,
      });
    }
  });
});
