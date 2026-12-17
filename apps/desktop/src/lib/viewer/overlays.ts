// What the image viewer draws over an image, and where. The backend says
// how a value looks (`OutputView.overlays`, `literalOverlays`); this module
// only finds those overlays in a run, keeps those in the image's frame and
// maps coordinates. Nothing here knows a node or value type.

import type { Handle } from '$lib/bindings/Handle';
import { IDENTITY, apply, inverse } from './affine';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { NodeReport } from '$lib/bindings/NodeReport';
import type { OutputView } from '$lib/bindings/OutputView';
import type { Overlay } from '$lib/bindings/Overlay';
import type { PortId } from '$lib/bindings/PortId';
import type { RunView } from '$lib/bindings/RunView';
import type { RunStep } from '$lib/graph/trace';
import type { ViewTransform } from './transform';

/**
 * The key of a node's outputs in a run: its id at the top level; inside a
 * subgraph run the steps that lead there, then the id (`call/0/load`).
 * The same path the backend uses for `RunView.nested_outputs`.
 */
export function outputPath(steps: readonly RunStep[], node: string): string {
  return [...steps.map((step) => `${step.node}/${step.index}`), node].join('/');
}

/** The outputs of the node at `path`, at the top level or in a subgraph run. */
export function outputsAt(run: RunView | null, path: string | null): OutputView[] {
  if (!run || path === null) return [];
  return run.node_outputs[path] ?? run.nested_outputs[path] ?? [];
}

/** A value of a run, identified by where it was produced. */
export interface RunValue {
  key: string;
  path: string;
  port: PortId;
  output: OutputView;
}

export function valueKey(path: string, port: PortId): string {
  return `${path}:${port}`;
}

/** Every output of a run in execution order, descending into subgraph runs. */
export function runValues(run: RunView | null): RunValue[] {
  if (!run) return [];
  const found: RunValue[] = [];
  const visit = (nodes: readonly NodeReport[], prefix: string, top: boolean) => {
    for (const report of nodes) {
      const path = `${prefix}${report.node}`;
      const outputs = top ? (run.node_outputs[path] ?? []) : (run.nested_outputs[path] ?? []);
      for (const output of outputs) found.push({ key: valueKey(path, output.port), path, port: output.port, output });
      (report.nested ?? []).forEach((nested, index) => visit(nested.nodes, `${path}/${index}/`, false));
    }
  };
  visit(run.report.nodes, '', true);
  return found;
}

/**
 * The images of a run, top level and nested, in execution order. An image
 * inside a value (an optional image, a list or struct of images) is listed
 * with its typed path after the port: `difference?`, `crops[2]` (D3).
 */
export function runImages(run: RunView | null): (RunValue & { info: ImageInfo })[] {
  return runValues(run).flatMap((value) => [
    ...(value.output.image ? [{ ...value, info: value.output.image }] : []),
    ...(value.output.images ?? []).map((item) => ({ ...value, key: `${value.key}${item.path}`, port: `${value.port}${item.path}`, info: item.image })),
  ]);
}

/** Overlays split into those drawn over an image of `frame` and the frames of the rest. */
export function partition(overlays: readonly Overlay[], frame: string): { drawn: Overlay[]; hidden: string[] } {
  const drawn: Overlay[] = [];
  const hidden = new Set<string>();
  for (const overlay of overlays) {
    if (overlay.frame === frame) drawn.push(overlay);
    else hidden.add(overlay.frame);
  }
  return { drawn, hidden: [...hidden].sort() };
}

/** Pixel size of what the viewer draws (a preview may be subsampled). */
export interface Raster {
  width: number;
  height: number;
}

/** Pixel coordinates to the image's frame (`ImageInfo::to_frame`). */
function toFrame(info: ImageInfo) {
  return info.to_frame ?? { ...IDENTITY, tx: info.origin_x, ty: info.origin_y };
}

/**
 * Screen position of a point in the image's frame. Pixel (i, j) covers
 * [i, i + 1) × [j, j + 1) and is placed in the frame by `to_frame` (for
 * a full image a translation by the origin; scaled for a resized image,
 * turned for a rotated one).
 */
export function toScreen(view: ViewTransform, info: ImageInfo, raster: Raster, x: number, y: number): [number, number] {
  const sx = info.width > 0 ? raster.width / info.width : 1;
  const sy = info.height > 0 ? raster.height / info.height : 1;
  const back = inverse(toFrame(info)) ?? IDENTITY;
  const [px, py] = apply(back, x, y);
  return [px * sx * view.scale + view.x, py * sy * view.scale + view.y];
}

/** The point in the image's frame under a screen position. */
export function fromScreen(view: ViewTransform, info: ImageInfo, raster: Raster, px: number, py: number): [number, number] {
  const sx = raster.width > 0 ? info.width / raster.width : 1;
  const sy = raster.height > 0 ? info.height / raster.height : 1;
  return apply(toFrame(info), ((px - view.x) / view.scale) * sx, ((py - view.y) / view.scale) * sy);
}

/** The handle within `radius` screen pixels of (px, py), nearest first. */
export function hitHandle(
  handles: readonly Handle[],
  view: ViewTransform,
  info: ImageInfo,
  raster: Raster,
  px: number,
  py: number,
  radius = 10,
): Handle | null {
  let best: Handle | null = null;
  let bestDistance = radius;
  for (const handle of handles) {
    const [hx, hy] = toScreen(view, info, raster, handle.x, handle.y);
    const distance = Math.hypot(hx - px, hy - py);
    if (distance <= bestDistance) {
      best = handle;
      bestDistance = distance;
    }
  }
  return best;
}
