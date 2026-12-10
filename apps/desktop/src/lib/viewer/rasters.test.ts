import { describe, expect, it } from 'vitest';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { RasterOverlay } from '$lib/bindings/RasterOverlay';
import { apply } from './affine';
import { describeValue, rasterPixel, rasterToScreen, sceneRasters } from './rasters';

const info: ImageInfo = {
  handle: 1,
  width: 100,
  height: 50,
  format: 'gray8',
  frame: 'image',
  origin_x: 0,
  origin_y: 0,
  to_frame: { a: 1, b: 0, c: 0, d: 1, tx: 0, ty: 0 },
  to_source: { a: 1, b: 0, c: 0, d: 1, tx: 0, ty: 0 },
  calibration: null,
  source: 1,
};

function raster(changes: Partial<RasterOverlay> = {}): RasterOverlay {
  return {
    values: 10,
    display: 11,
    kind: 'mask',
    width: 50,
    height: 25,
    format: 'gray8',
    // Half resolution: two image pixels per raster pixel.
    to_frame: { a: 2, b: 0, c: 0, d: 2, tx: 0, ty: 0 },
    source: 1,
    color_map: { kind: 'single', color: [255, 0, 0, 255] },
    range: null,
    opacity: 0.5,
    interpolation: 'nearest',
    problem: null,
    ...changes,
  };
}

describe('raster overlays', () => {
  it('places a raster at another resolution by its pixel mapping', () => {
    const view = { scale: 3, x: 10, y: 20 };
    // A preview of 25 x 12.5 would be half the raster: use the full raster.
    const map = rasterToScreen(view, info, { width: 100, height: 50 }, raster(), { width: 50, height: 25 })!;
    // Raster pixel (5, 5) is image pixel (10, 10): screen 10 + 30, 20 + 30.
    expect(apply(map, 5, 5)).toEqual([40, 50]);
    // A subsampled preview of the raster covers the same area.
    const coarse = rasterToScreen(view, info, { width: 100, height: 50 }, raster(), { width: 25, height: 13 })!;
    expect(apply(coarse, 25, 13)[0]).toBeCloseTo(apply(map, 50, 25)[0]);
  });

  it('finds the raster pixel under a frame point, or none outside', () => {
    expect(rasterPixel(raster(), 9.5, 3)).toEqual({ x: 4, y: 1 });
    expect(rasterPixel(raster(), 100, 3)).toBeNull();
    expect(rasterPixel(raster(), -0.1, 3)).toBeNull();
  });

  it('lists rasters the backend did not store instead of dropping them', () => {
    const layer = { key: 'a:drawing', path: 'a', style: { color: '#fff', width: 1, opacity: 1 }, selection: false, locked: false };
    const scene = [
      {
        ...layer,
        overlays: [{ frame: 'image', shapes: [], rasters: [raster(), raster({ values: null, display: null, problem: 'raster-overlay-limit: at most 32' })] }],
      },
    ];
    const { drawn, problems } = sceneRasters(scene);
    expect(drawn).toHaveLength(1);
    expect(problems).toEqual([{ key: 'a:drawing', problem: 'raster-overlay-limit: at most 32' }]);
  });

  it('reads values as classes, inside/outside or numbers', () => {
    const labels = raster({ kind: 'labels', color_map: { kind: 'labels' } });
    expect(describeValue(labels, 17)).toBe('label 17');
    expect(describeValue(labels, 0)).toBe('0 (background)');
    expect(describeValue(labels, -1)).toBe('-1 (ignored)');
    const palette = raster({ kind: 'categories', color_map: { kind: 'palette', entries: [{ value: 2, color: [0, 0, 255, 255], name: 'dent' }], other: null } });
    expect(describeValue(palette, 2)).toBe('2 (dent)');
    expect(describeValue(palette, 3)).toBe('3');
    expect(describeValue(raster(), 255)).toBe('255 (inside)');
    expect(describeValue(raster({ kind: 'field' }), 0.123456)).toBe('0.1235');
    expect(describeValue(raster({ kind: 'field' }), NaN)).toBe('no value');
  });
});
