// One picture of a viewer: a coarse overview of all of it and tiles of the
// detail on screen (`viewer/raster.ts`), fetched when needed.

import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { Preview, Region, RegionRequest } from '$lib/backend/preview';
import { levelFor, makeTile, OVERVIEW_DIMENSION, paintTile, TileCache, tileKey, tilesCovering, visibleSource } from './raster';
import type { Size, ViewTransform } from './transform';

export interface PixelSource {
  fetchPreview(handle: number, maxDimension: number): Promise<Preview>;
  fetchRegion(handle: number, region: RegionRequest): Promise<Region>;
}

function surfaceOf(p: Preview): HTMLCanvasElement | null {
  const c = document.createElement('canvas');
  c.width = p.width;
  c.height = p.height;
  const context = c.getContext('2d');
  if (!context) return null;
  const data = context.createImageData(p.width, p.height);
  data.data.set(p.pixels);
  context.putImageData(data, 0, 0);
  return c;
}

/** How often a picture that could not be fetched is asked for again. */
const RETRIES = 2;

export class Picture {
  info = $state.raw<ImageInfo | null>(null);
  /** Why the picture shown could not be fetched, after it was asked for again; null while it can be. */
  problem = $state<string | null>(null);
  #overview = $state.raw<{ handle: number; surface: HTMLCanvasElement | null } | null>(null);
  #tiles = $state(0);
  readonly #cache = new TileCache(64 * 1024 * 1024);
  readonly #pending = new Set<string>();
  readonly #source: PixelSource;

  readonly #transparent: boolean;

  constructor(source: PixelSource, transparent = false) {
    this.#source = source;
    this.#transparent = transparent;
  }

  /** Whether all of the image shown is there, at least coarsely. */
  get ready(): boolean {
    return this.info !== null && this.#overview?.handle === this.info.handle;
  }

  /** Shows an image. One of the same size stays on screen until the new one is there. */
  show(info: ImageInfo | null): void {
    const before = this.info;
    if (info?.handle === before?.handle) return;
    this.info = info;
    if (!info) {
      this.#overview = null;
      this.#cache.retain(new Set());
      return;
    }
    if (before?.width !== info.width || before.height !== info.height) this.#overview = null;
    this.problem = null;
    this.#fetch(info, 0);
  }

  /** The overview of `info`; asked for again twice, then the reason is said. */
  #fetch(info: ImageInfo, tried: number): void {
    this.#source.fetchPreview(info.handle, OVERVIEW_DIMENSION).then(
      (p) => {
        if (this.info?.handle !== info.handle) return;
        this.#overview = { handle: info.handle, surface: surfaceOf(p) };
        this.#cache.retain(new Set([info.handle]));
      },
      (error: unknown) => {
        if (this.info?.handle !== info.handle) return;
        if (tried < RETRIES) setTimeout(() => this.info?.handle === info.handle && this.#fetch(info, tried + 1), 150 * (tried + 1));
        else this.problem = `The picture could not be loaded: ${error instanceof Error ? error.message : String(error)}`;
      },
    );
  }

  /** Asks for the detail on screen that the overview does not have. */
  want(view: ViewTransform, size: Size, ratio: number): void {
    const info = this.info;
    if (!info) return;
    const level = levelFor(view.scale * ratio);
    if (2 ** level >= Math.max(info.width, info.height) / OVERVIEW_DIMENSION) return;
    const rect = visibleSource(view, size, info);
    if (!rect) return;
    for (const region of tilesCovering(level, rect, info)) {
      const key = tileKey(info.handle, region);
      if (this.#pending.has(key) || this.#cache.get(key)) continue;
      this.#pending.add(key);
      this.#source
        .fetchRegion(info.handle, region)
        .then((r) => {
          this.#cache.put(key, makeTile(info.handle, r));
          this.#tiles += 1;
        })
        .catch(() => {})
        .finally(() => this.#pending.delete(key));
    }
  }

  /** Paints what is there into a canvas of `size` CSS pixels. */
  paint(context: CanvasRenderingContext2D, view: ViewTransform, size: Size, ratio: number): void {
    void this.#tiles;
    context.setTransform(1, 0, 0, 1, 0, 0);
    context.clearRect(0, 0, context.canvas.width, context.canvas.height);
    const [info, overview] = [this.info, this.#overview];
    if (!info || !overview) return;
    context.setTransform(view.scale * ratio, 0, 0, view.scale * ratio, view.x * ratio, view.y * ratio);
    context.imageSmoothingEnabled = view.scale * ratio < 1;
    if (overview.surface) context.drawImage(overview.surface, 0, 0, info.width, info.height);
    const rect = visibleSource(view, size, info);
    if (!rect) return;
    // Tiles of the picture the overview is of, never of another one.
    for (const region of tilesCovering(levelFor(view.scale * ratio), rect, info)) {
      const tile = this.#cache.peek(tileKey(overview.handle, region));
      if (!tile) continue;
      // Where it is transparent, the coarser picture must not show through.
      if (this.#transparent) context.clearRect(region.x, region.y, region.width, region.height);
      paintTile(context, tile);
    }
  }
}
