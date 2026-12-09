import { describe, expect, it } from 'vitest';
import { decodeRegion, encodeRegion, regionPixel, regionToRgba, type Region } from '$lib/backend/preview';
import { cachedPixel, levelFor, makeTile, TILE, TileCache, tileKey, tilesCovering, visibleSource } from './raster';

function region(x: number, y: number, outWidth: number, outHeight: number, channels: 1 | 3 | 4, level = 0): Region {
  const data = Uint8Array.from({ length: outWidth * outHeight * channels }, (_, i) => i % 256);
  const span = 2 ** level;
  const header = {
    x,
    y,
    width: outWidth * span,
    height: outHeight * span,
    level,
    outWidth,
    outHeight,
    channels,
    sourceWidth: 6000,
    sourceHeight: 4000,
  };
  return decodeRegion(encodeRegion(header, data));
}

describe('image regions', () => {
  it('decode what the backend encodes and expand gray for drawing', () => {
    const gray = region(512, 0, 2, 1, 1);
    expect([gray.x, gray.y, gray.outWidth, gray.channels, gray.sourceWidth]).toEqual([512, 0, 2, 1, 6000]);
    expect([...regionToRgba(gray)]).toEqual([0, 0, 0, 255, 1, 1, 1, 255]);
    expect(regionPixel(gray, 1, 0)).toEqual([1]);
    expect(regionPixel(gray, 2, 0)).toBeNull();
    const rgb = region(0, 0, 1, 1, 3);
    expect([...regionToRgba(rgb)]).toEqual([0, 1, 2, 255]);
    expect(() => decodeRegion(new ArrayBuffer(10))).toThrow(/truncated/);
  });
});

describe('the raster layer', () => {
  it('chooses the level whose pixels are at least a device pixel', () => {
    expect(levelFor(4)).toBe(0);
    expect(levelFor(1)).toBe(0);
    expect(levelFor(0.6)).toBe(0);
    expect(levelFor(0.5)).toBe(1);
    expect(levelFor(0.2)).toBe(2);
    expect(levelFor(1e-9)).toBe(12);
  });

  it('fetches only the tiles of the visible part of the image', () => {
    const source = { width: 6000, height: 4000 };
    // At 100 % in an 800×600 area scrolled to (1000, 1000) of the source.
    const view = { scale: 1, x: -1000, y: -1000 };
    const rect = visibleSource(view, { width: 800, height: 600 }, source)!;
    expect(rect).toEqual({ x0: 1000, y0: 1000, x1: 1800, y1: 1600 });
    const tiles = tilesCovering(0, rect, source);
    const rows = [512, 1024, 1536];
    expect(tiles.map((t) => [t.x, t.y])).toEqual(rows.flatMap((y) => rows.map((x) => [x, y])));
    // A whole 6000×4000 image fitted to the area: a few tiles of a deep level.
    const whole = visibleSource({ scale: 0.13, x: 10, y: 40 }, { width: 800, height: 600 }, source)!;
    const level = levelFor(0.13);
    const fitted = tilesCovering(level, whole, source);
    expect(level).toBe(2);
    expect(fitted.length).toBe(Math.ceil(6000 / (TILE * 4)) * Math.ceil(4000 / (TILE * 4)));
    // Edge tiles are clipped to the image.
    expect(fitted.at(-1)).toMatchObject({
      width: 6000 - 2 * 2048,
      height: 4000 - 2048,
    });
    expect(visibleSource({ scale: 1, x: 5000, y: 0 }, { width: 800, height: 600 }, source)).toBeNull();
  });

  it('keeps the cache within its budget, least recently used first', () => {
    const cache = new TileCache(3 * (TILE * TILE * 5));
    const put = (x: number) =>
      cache.put(tileKey(1, { x, y: 0, width: TILE, height: TILE, level: 0 }), makeTile(1, region(x, 0, TILE, TILE, 1)));
    put(0);
    put(512);
    put(1024);
    expect(cache.size).toBe(3);
    // Using the first keeps it; the second is the least recently used.
    cache.get(tileKey(1, { x: 0, y: 0, width: TILE, height: TILE, level: 0 }));
    put(1536);
    expect(cache.size).toBe(3);
    expect(cache.bytes).toBeLessThanOrEqual(cache.budget);
    expect(cache.peek(tileKey(1, { x: 512, y: 0, width: TILE, height: TILE, level: 0 }))).toBeUndefined();
    expect(cache.peek(tileKey(1, { x: 0, y: 0, width: TILE, height: TILE, level: 0 }))).toBeDefined();
    // Tiles of an image that is no longer shown are dropped.
    cache.retain(new Set([2]));
    expect(cache.size).toBe(0);
    expect(cache.bytes).toBe(0);
  });

  it('reads exact pixel values only from full-resolution tiles', () => {
    const cache = new TileCache();
    cache.put(tileKey(7, { x: 512, y: 0, width: TILE, height: TILE, level: 0 }), makeTile(7, region(512, 0, TILE, TILE, 1)));
    // Pixel (515, 1) is output pixel (3, 1) of that tile: index 1 * 512 + 3.
    expect(cachedPixel(cache, 7, 515, 1)).toEqual({
      values: [(512 + 3) % 256],
      channels: 1,
    });
    expect(cachedPixel(cache, 7, 10, 1)).toBeNull();
    expect(cachedPixel(cache, 8, 515, 1)).toBeNull();
  });
});
