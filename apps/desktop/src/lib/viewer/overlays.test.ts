import { describe, expect, it } from 'vitest';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import { fixtures } from '../../test/fake-backend';
import { fromScreen, hitHandle, outputPath, outputsAt, partition, runImages, runValues, toScreen } from './overlays';

describe('overlays of a run', () => {
  it('finds values and images inside subgraph runs by the backend path', () => {
    const run = fixtures.spatialRun();
    expect(outputPath([], 'load')).toBe('load');
    expect(outputPath([{ node: 'call', index: 0 }], 'load')).toBe('call/0/load');
    expect(outputsAt(run, 'call/0/load')[0]?.image?.width).toBe(4);
    expect(outputsAt(run, 'ring')[0]?.overlays?.[0]?.shapes[0]).toEqual({ kind: 'circle', x: 3, y: 3, radius: 2 });
    // In execution order: here the call ran before the top-level load.
    expect(runImages(run).map((image) => image.key).sort()).toEqual(['call/0/load:image', 'load:image']);
    const keys = runValues(run).map((value) => value.key);
    expect(keys).toContain('call/0/spot:value');
    expect(keys.indexOf('call/0/spot:value')).toBeGreaterThan(keys.indexOf('call/0/load:image'));
  });

  it('lists images inside values after their port, with their path (D3)', () => {
    const run = structuredClone(fixtures.spatialRun());
    const image = run.node_outputs['load']![0]!.image!;
    run.node_outputs['load']!.push({ port: 'difference', value: run.node_outputs['load']![0]!.value, image: null, images: [{ path: '?', image }, { path: '[1].mask', image }] });
    const nested = runImages(run).filter((entry) => entry.path === 'load' && entry.port !== 'image');
    expect(nested.map((entry) => [entry.key, entry.port])).toEqual([
      ['load:difference?', 'difference?'],
      ['load:difference[1].mask', 'difference[1].mask'],
    ]);
    expect(nested[0]!.info).toBe(image);
  });

  it('draws only overlays in the frame of the image and names the others', () => {
    const run = fixtures.spatialRun();
    const overlays = runValues(run).flatMap((value) => value.output.overlays ?? []);
    const { drawn, hidden } = partition(overlays, 'image');
    expect(drawn.length).toBeGreaterThan(0);
    expect(drawn.every((overlay) => overlay.frame === 'image')).toBe(true);
    expect(hidden).toEqual(['part']);
  });
});

describe('overlay coordinates', () => {
  const info: ImageInfo = {
    handle: 1,
    width: 100,
    height: 50,
    format: 'gray8',
    frame: 'image',
    origin_x: 20,
    origin_y: 10,
    to_frame: { a: 1, b: 0, c: 0, d: 1, tx: 20, ty: 10 },
    to_source: { a: 1, b: 0, c: 0, d: 1, tx: 20, ty: 10 },
    calibration: null,
    source: 1,
  };
  const view = { scale: 2, x: 5, y: 7 };

  it('places frame coordinates on the screen through the origin and a subsampled preview', () => {
    // A crop at (20, 10): the frame point (20, 10) is the corner of pixel (0, 0).
    expect(toScreen(view, info, { width: 100, height: 50 }, 20, 10)).toEqual([5, 7]);
    expect(toScreen(view, info, { width: 100, height: 50 }, 21.5, 10.5)).toEqual([8, 8]);
    // A preview at half size: the same point, half as far.
    expect(toScreen(view, info, { width: 50, height: 25 }, 30, 10)).toEqual([15, 7]);
    const [x, y] = fromScreen(view, info, { width: 50, height: 25 }, 15, 7);
    expect([x, y]).toEqual([30, 10]);
  });

  it('places frame coordinates through a scaled and a rotated pixel mapping', () => {
    // Pixels of half a frame unit (a resized image).
    const resized = { ...info, to_frame: { a: 0.5, b: 0, c: 0, d: 0.5, tx: 0, ty: 0 } };
    expect(toScreen(view, resized, { width: 100, height: 50 }, 1, 1)).toEqual([9, 11]);
    // Pixel x along the frame's y (a quarter turn): frame (0, 3) is pixel (3, 0).
    const turned = { ...info, to_frame: { a: 0, b: -1, c: 1, d: 0, tx: 0, ty: 0 } };
    const [sx, sy] = toScreen(view, turned, { width: 100, height: 50 }, 0, 3);
    expect(sx).toBeCloseTo(11);
    expect(sy).toBeCloseTo(7);
    const [fx, fy] = fromScreen(view, turned, { width: 100, height: 50 }, 11, 7);
    expect(fx).toBeCloseTo(0);
    expect(fy).toBeCloseTo(3);
  });

  it('picks the nearest handle within reach', () => {
    const handles = [
      { id: 'center', name: 'Centre', x: 30, y: 20 },
      { id: 'corner', name: 'Size', x: 32, y: 20 },
    ];
    const raster = { width: 100, height: 50 };
    const [cx, cy] = toScreen(view, info, raster, 32, 20);
    expect(hitHandle(handles, view, info, raster, cx + 1, cy)?.id).toBe('corner');
    expect(hitHandle(handles, view, info, raster, cx - 3.5, cy)?.id).toBe('center');
    expect(hitHandle(handles, view, info, raster, cx + 50, cy)).toBeNull();
  });
});
