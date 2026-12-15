// The overlay layer manager in the image viewer: layers are added from the
// inspector, reordered, restyled and hidden — presentation only, nothing is
// sent to the backend as an edit.
import { beforeAll, describe, expect, it } from 'vitest';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import { settle } from '$lib/shell/kept';
import ImageViewer from './ImageViewer.svelte';

beforeAll(registerBuiltins);

async function spatial() {
  const backend = new FakeBackend();
  backend.doc = fixtures.spatialDocument();
  backend.nextRun = fixtures.spatialRun();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('overlay layers', () => {
  it('lists the layers top first and changes their order, style and visibility', async () => {
    const { model, backend } = await spatial();
    render(ImageViewer, { model });
    await model.runWorkflow();
    await fireEvent.change(screen.getByLabelText('Image output'), { target: { value: 'load:image' } });
    model.toggleOverlay('ring', 'value');
    model.toggleOverlay('box', 'center');
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('2 overlays'));

    await fireEvent.click(screen.getByLabelText('Overlay layers'));
    const rows = () => [...screen.getByTestId('overlay-layers').querySelectorAll('[data-testid^="layer-"]')].map((row) => row.getAttribute('data-testid'));
    expect(rows()).toEqual(['layer-box:center', 'layer-ring:value']);
    expect(model.layers.map((l) => l.style.color)).toEqual(['#22d3ee', '#a3e635']);

    await fireEvent.click(screen.getByLabelText('Raise ring:value'));
    // Bottom first: the ring is now drawn over the point.
    expect(model.shownOverlays).toEqual(['box:center', 'ring:value']);
    expect(rows()).toEqual(['layer-ring:value', 'layer-box:center']);

    await fireEvent.click(screen.getByLabelText('Colour of ring:value'));
    await fireEvent.input(screen.getByTestId('color-hex'), { target: { value: '#ff0000' } });
    await fireEvent.keyDown(screen.getByTestId('color-hex'), { key: 'Enter' });
    await fireEvent.click(screen.getByLabelText('More about ring:value'));
    await fireEvent.input(screen.getByLabelText('Line width of ring:value'), { target: { value: '3' } });
    expect(model.layers.find((l) => l.key === 'ring:value')?.style).toEqual({ color: '#ff0000', width: 3, opacity: 1 });

    // One alone for a moment; both are drawn again as they were.
    await fireEvent.click(screen.getByLabelText('Show ring:value'), { altKey: true });
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('1 overlay'));
    expect(model.layers.every((l) => l.visible)).toBe(true);
    await fireEvent.click(screen.getByLabelText('Show ring:value'), { altKey: true });
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('2 overlays'));

    await fireEvent.click(screen.getByLabelText('Show box:center'));
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('1 overlay'));
    await fireEvent.click(screen.getByTestId('layers-hide-all'));
    await waitFor(() => expect(screen.queryByTestId('overlay-count')).toBeNull());
    await fireEvent.click(screen.getByTestId('layers-hide-all'));
    await fireEvent.click(screen.getByLabelText('Remove layer ring:value'));
    expect(model.shownOverlays).toEqual(['box:center']);

    // Presentation only: nothing was sent as an edit or a layout change.
    expect(backend.callsTo('applyEdit')).toEqual([]);
    expect(backend.callsTo('applyEdits')).toEqual([]);
    expect(backend.callsTo('updateLayout')).toEqual([]);
  });

  it('draws run overlays of another frame through the one placement the run found for it', async () => {
    const { model, backend } = await spatial();
    render(ImageViewer, { model });
    await model.runWorkflow();
    await fireEvent.change(screen.getByLabelText('Image output'), { target: { value: 'load:image' } });
    model.select(['part']);
    await waitFor(() => expect(screen.getByTestId('overlay-hidden').textContent).toContain('frame part ≠ image'));

    // With one fitting placement the part's overlays are mapped into the image frame by the backend.
    const fixture = { from: 'part', to: 'image', x: 1, y: 2, angle: 0, scale: 1 };
    backend.placements.set('part', [
      { node: 'locate', port: 'fixture', placement: fixture },
      { node: 'old', port: 'fixture', placement: { ...fixture, source: 9 }, problem: { severity: 'error', code: 'stale-fixture', message: 'stale', location: { kind: 'workflow' } } },
    ] as never);
    model.select([]);
    await waitFor(() => expect(screen.queryByTestId('overlay-hidden')).toBeNull());
    model.select(['part']);
    await waitFor(() => expect(screen.getByTestId('overlay-placed-part').textContent).toBe('frame part through locate.fixture'));
    expect(screen.queryByTestId('overlay-hidden')).toBeNull();
    expect(screen.getByTestId('overlay-count').textContent).toBe('1 overlay');
    const [[overlays, placement]] = backend.callsTo('placeOverlays') as [[{ frame: string }[], unknown]];
    expect(overlays.map((o) => o.frame)).toEqual(['part']);
    expect(placement).toEqual(fixture);
  });

  it('switches every layer with a preset in one gesture and keeps saved presets for the workflow, not in its file', async () => {
    localStorage.clear();
    const backend = new FakeBackend();
    backend.doc = { ...fixtures.spatialDocument(), path: 'C:/parts/spatial.ovflow.json' };
    backend.nextRun = fixtures.spatialRun();
    const model = new AppModel(backend);
    await model.init();
    render(ImageViewer, { model });
    await model.runWorkflow();
    await fireEvent.change(screen.getByLabelText('Image output'), { target: { value: 'load:image' } });
    model.toggleOverlay('ring', 'value');
    model.toggleOverlay('box', 'center');
    await fireEvent.click(screen.getByLabelText('Overlay layers'));
    const preset = () => screen.getByLabelText('Overlay preset') as HTMLSelectElement;
    expect(preset().value).toBe('Everything');

    // A look of one's own: the box alone, without text, half opaque.
    await fireEvent.click(screen.getByLabelText('Show ring:value'));
    model.overlayLabelsHidden = true;
    model.overlayOpacity = 0.5;
    await waitFor(() => expect(preset().value).toBe(''));
    await fireEvent.click(screen.getByTestId('overlay-preset-save'));
    await fireEvent.input(screen.getByLabelText('Name of the new preset'), { target: { value: 'Inspection' } });
    await fireEvent.keyDown(screen.getByLabelText('Name of the new preset'), { key: 'Enter' });
    await waitFor(() => expect(preset().value).toBe('Inspection'));

    // Everything, in one step; then the saved look again, in one step.
    await fireEvent.change(preset(), { target: { value: 'Everything' } });
    expect(model.layers.every((l) => l.visible)).toBe(true);
    expect([model.overlayLabelsHidden, model.overlayOpacity]).toEqual([false, 1]);
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('2 overlays'));
    await fireEvent.change(preset(), { target: { value: 'Inspection' } });
    expect(model.layers.find((l) => l.key === 'ring:value')?.visible).toBe(false);
    expect([model.overlayLabelsHidden, model.overlayOpacity]).toEqual([true, 0.5]);
    await waitFor(() => expect(screen.getByTestId('overlay-count').textContent).toBe('1 overlay'));

    // Kept with the workflow's place in this window, and nothing was sent to the backend.
    settle();
    expect(localStorage.getItem('openvision.places')).toContain('"Inspection"');
    expect(backend.callsTo('applyEdit')).toEqual([]);
    expect(backend.callsTo('updateLayout')).toEqual([]);
    const again = new AppModel(backend);
    await again.init();
    expect(again.overlayPresets.map((p) => p.name)).toEqual(['Inspection']);
    again.applyOverlayPreset('Inspection');
    expect(again.layers.map((l) => [l.key, l.visible])).toEqual([
      ['ring:value', false],
      ['box:center', true],
    ]);

    // A saved preset can be deleted; built-in names are not taken.
    await fireEvent.click(screen.getByTestId('overlay-preset-delete'));
    expect(model.overlayPresets).toEqual([]);
    expect(model.saveOverlayPreset('Everything')).toBe(false);
  });
});
