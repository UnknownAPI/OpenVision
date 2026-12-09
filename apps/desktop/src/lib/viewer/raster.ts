// The raster layer of the image viewer: which pixels to fetch for the
// current view, a bounded cache of what was fetched, and painting it.
//
// Coordinates here are source pixels of the image (`view` maps them to CSS
// pixels of the viewer: `screen = source * scale + offset`). An image is
// shown first from one small overview (`fetchPreview`, at most
// OVERVIEW_DIMENSION on its longer edge), then, where the view needs more
// detail than the overview has, from tiles of TILE × TILE output pixels at
// the level the zoom asks for (`fetchRegion`): level L averages 2^L source
// pixels per output pixel, level 0 is the source itself. Zooming or panning
// fetches only tiles that are visible and not cached; the full-resolution
// image never crosses as a whole. Pixel values for the readout always come
// from level 0, never from a reduced view.

import type { Region, RegionRequest } from '$lib/backend/preview';
import { regionPixel, regionToRgba } from '$lib/backend/preview';
import type { Size, ViewTransform } from './transform';

/** Output pixels per tile edge. */
export const TILE = 512;
/** Longest edge of the overview fetched first. */
export const OVERVIEW_DIMENSION = 1024;
/** Deepest level the backend serves (`ov_session::MAX_REGION_LEVEL`). */
export const MAX_LEVEL = 12;
/** Default budget of the tile cache, in bytes of RGBA (what a tile costs to draw). */
export const DEFAULT_CACHE_BYTES = 256 * 1024 * 1024;

/**
 * The level whose output pixels are no smaller than a device pixel:
 * `deviceScale` is device pixels per source pixel (view scale × ratio).
 */
export function levelFor(deviceScale: number): number {
  if (!(deviceScale > 0) || deviceScale >= 1) return 0;
  return Math.min(MAX_LEVEL, Math.floor(Math.log2(1 / deviceScale)));
}

/** The part of the source visible in an area of `size` CSS pixels, clipped to the image. */
export function visibleSource(view: ViewTransform, size: Size, source: Size): { x0: number; y0: number; x1: number; y1: number } | null {
  const x0 = Math.max(0, Math.floor(-view.x / view.scale));
  const y0 = Math.max(0, Math.floor(-view.y / view.scale));
  const x1 = Math.min(source.width, Math.ceil((size.width - view.x) / view.scale));
  const y1 = Math.min(source.height, Math.ceil((size.height - view.y) / view.scale));
  return x1 > x0 && y1 > y0 ? { x0, y0, x1, y1 } : null;
}

/** The tiles of `level` that cover a source rectangle. */
export function tilesCovering(level: number, rect: { x0: number; y0: number; x1: number; y1: number }, source: Size): RegionRequest[] {
  const span = TILE * 2 ** level;
  const tiles: RegionRequest[] = [];
  for (let ty = Math.floor(rect.y0 / span); ty * span < rect.y1; ty++) {
    for (let tx = Math.floor(rect.x0 / span); tx * span < rect.x1; tx++) {
      const x = tx * span;
      const y = ty * span;
      tiles.push({
        x,
        y,
        width: Math.min(span, source.width - x),
        height: Math.min(span, source.height - y),
        level,
      });
    }
  }
  return tiles;
}

export const tileKey = (handle: number, r: RegionRequest) => `${handle}/${r.level}/${r.x}/${r.y}`;

/** A fetched tile, ready to draw. */
export interface Tile {
  handle: number;
  region: Region;
  /** What is drawn: a canvas with the tile's RGBA pixels, or null without a 2D canvas. */
  surface: CanvasImageSource | null;
  /** RGBA bytes held for drawing plus the raw bytes kept for exact readout. */
  bytes: number;
}

/**
 * Tiles by key, least recently used dropped first when the bytes exceed the
 * budget. Holding a tile keeps its buffer alive; nothing else does.
 */
export class TileCache {
  #tiles = new Map<string, Tile>();
  #bytes = 0;

  constructor(readonly budget = DEFAULT_CACHE_BYTES) {}

  get(key: string): Tile | undefined {
    const tile = this.#tiles.get(key);
    if (tile) {
      // Most recently used last.
      this.#tiles.delete(key);
      this.#tiles.set(key, tile);
    }
    return tile;
  }

  /** Looks a tile up without marking it used. */
  peek(key: string): Tile | undefined {
    return this.#tiles.get(key);
  }

  put(key: string, tile: Tile): void {
    const old = this.#tiles.get(key);
    if (old) {
      this.#bytes -= old.bytes;
      this.#tiles.delete(key);
    }
    this.#tiles.set(key, tile);
    this.#bytes += tile.bytes;
    for (const [oldest, entry] of this.#tiles) {
      if (this.#bytes <= this.budget || oldest === key) break;
      this.#tiles.delete(oldest);
      this.#bytes -= entry.bytes;
    }
  }

  /** Drops every tile of an image no longer shown (its handle went stale). */
  retain(handles: ReadonlySet<number>): void {
    for (const [key, tile] of this.#tiles) {
      if (!handles.has(tile.handle)) {
        this.#tiles.delete(key);
        this.#bytes -= tile.bytes;
      }
    }
  }

  get size(): number {
    return this.#tiles.size;
  }

  get bytes(): number {
    return this.#bytes;
  }
}

/** Builds a drawable tile from a fetched region. */
export function makeTile(handle: number, region: Region): Tile {
  const rgba = regionToRgba(region);
  let surface: HTMLCanvasElement | null = null;
  if (typeof document !== 'undefined') {
    const canvas = document.createElement('canvas');
    canvas.width = region.outWidth;
    canvas.height = region.outHeight;
    const context = canvas.getContext('2d');
    if (context) {
      const data = context.createImageData(region.outWidth, region.outHeight);
      data.data.set(rgba);
      context.putImageData(data, 0, 0);
      surface = canvas;
    }
  }
  return { handle, region, surface, bytes: rgba.length + region.data.length };
}

/** The exact values of source pixel (x, y) if its level-0 tile is cached. */
export function cachedPixel(cache: TileCache, handle: number, x: number, y: number): { values: number[]; channels: number } | null {
  const x0 = Math.floor(x / TILE) * TILE;
  const y0 = Math.floor(y / TILE) * TILE;
  const tile = cache.peek(tileKey(handle, { x: x0, y: y0, width: TILE, height: TILE, level: 0 }));
  if (!tile) return null;
  const values = regionPixel(tile.region, x - x0, y - y0);
  return values ? { values, channels: tile.region.channels } : null;
}

/** Draws a tile at its place in source coordinates (the context maps source → device pixels). */
export function paintTile(context: CanvasRenderingContext2D, tile: Tile): void {
  if (!tile.surface) return;
  const { x, y, width, height } = tile.region;
  context.drawImage(tile.surface, x, y, width, height);
}
