// Raster overlays in the viewer (ADR 0033). The backend stores each
// raster's values and its coloured raster as images of the run and says
// where the raster lies in its frame (`to_frame`); this module only
// places the coloured raster on the screen and finds the raster pixel
// under a point. Colours, value ranges and interpolation rules are the
// backend's: nothing here colours or resamples values.

import type { Affine2 } from '$lib/bindings/Affine2';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { RasterOverlay } from '$lib/bindings/RasterOverlay';
import { IDENTITY, apply, compose, inverse } from './affine';
import type { SceneLayer } from './layers';
import type { Raster } from './overlays';
import type { ViewTransform } from './transform';

/** A raster drawn by a layer. */
export interface SceneRaster {
  /** The layer (run value) that draws it. */
  key: string;
  raster: RasterOverlay;
}

/** The rasters of the scene, bottom first; those the backend did not store are in `problems`. */
export function sceneRasters(scene: readonly SceneLayer[]): { drawn: SceneRaster[]; problems: { key: string; problem: string }[] } {
  const drawn: SceneRaster[] = [];
  const problems: { key: string; problem: string }[] = [];
  for (const layer of scene) {
    for (const overlay of layer.overlays) {
      for (const raster of overlay.rasters ?? []) {
        if (raster.display !== null && raster.values !== null && raster.problem === null) drawn.push({ key: layer.key, raster });
        else problems.push({ key: layer.key, problem: raster.problem ?? 'not stored' });
      }
    }
  }
  return { drawn, problems };
}

function imageToFrame(info: ImageInfo): Affine2 {
  return info.to_frame ?? { ...IDENTITY, tx: info.origin_x, ty: info.origin_y };
}

/**
 * The map from pixels of a raster's coloured preview (`preview` pixels
 * wide and high) to screen coordinates over the shown image: preview
 * pixels to raster pixels, raster pixels to the frame, the frame to the
 * shown image's pixels, those to the screen. Null if a mapping collapses.
 */
export function rasterToScreen(
  view: ViewTransform,
  info: ImageInfo,
  shown: Raster,
  raster: RasterOverlay,
  preview: { width: number; height: number },
): Affine2 | null {
  const toImage = inverse(imageToFrame(info));
  if (!toImage || preview.width === 0 || preview.height === 0) return null;
  const previewToRaster: Affine2 = { a: raster.width / preview.width, b: 0, c: 0, d: raster.height / preview.height, tx: 0, ty: 0 };
  const sx = info.width > 0 ? shown.width / info.width : 1;
  const sy = info.height > 0 ? shown.height / info.height : 1;
  const imageToScreen: Affine2 = { a: sx * view.scale, b: 0, c: 0, d: sy * view.scale, tx: view.x, ty: view.y };
  return compose(compose(compose(previewToRaster, raster.to_frame), toImage), imageToScreen);
}

/** The raster pixel at a point of the frame, or null outside the raster. */
export function rasterPixel(raster: RasterOverlay, x: number, y: number): { x: number; y: number } | null {
  const back = inverse(raster.to_frame);
  if (!back) return null;
  const [px, py] = apply(back, x, y);
  const [ix, iy] = [Math.floor(px), Math.floor(py)];
  if (ix < 0 || iy < 0 || ix >= raster.width || iy >= raster.height) return null;
  return { x: ix, y: iy };
}

/** How a raster value reads for people: a class name for a palette, the meaning of a mask or label value, else the number (NaN: no value). */
export function describeValue(raster: RasterOverlay, value: number): string {
  if (!Number.isFinite(value)) return 'no value';
  if (raster.color_map.kind === 'palette') {
    const entry = raster.color_map.entries.find((e) => e.value === value);
    return entry ? `${value} (${entry.name})` : `${value}`;
  }
  if (raster.kind === 'mask') return value !== 0 ? `${value} (inside)` : '0 (outside)';
  if (raster.kind === 'labels') return value > 0 ? `label ${value}` : value === 0 ? '0 (background)' : `${value} (ignored)`;
  return Number.isInteger(value) ? `${value}` : value.toPrecision(4);
}
