// Overlay layers: which run values the viewer draws, in which order and
// style. Layers are presentation state of this window only — never part of
// the workflow or its layout — so hiding or restyling overlays cannot change
// what a workflow computes. The overlays themselves come from the backend.

import type { Overlay } from '$lib/bindings/Overlay';
import type { Shape } from '$lib/bindings/Shape';
import type { RunValue } from './overlays';

export interface LayerStyle {
  /** CSS colour of strokes, fills and text. */
  color: string;
  /** Stroke width in screen pixels: lines stay this thin at any zoom. */
  width: number;
  /** 0 (invisible) to 1. */
  opacity: number;
}

export interface Layer {
  /** The run value it draws (`valueKey`). */
  key: string;
  visible: boolean;
  style: LayerStyle;
}

/** Colours given to new layers in turn. */
export const PALETTE = ['#22d3ee', '#a3e635', '#f472b6', '#fb923c', '#a78bfa', '#34d399'];

/** How the selected node's outputs are drawn when they are no layer of their own. */
export const SELECTION_STYLE: LayerStyle = { color: '#22d3ee', width: 1.5, opacity: 1 };

/** A new layer for `key`, coloured differently from the layers that exist. */
export function newLayer(key: string, existing: readonly Layer[]): Layer {
  const used = new Set(existing.map((layer) => layer.style.color));
  const color = PALETTE.find((c) => !used.has(c)) ?? PALETTE[existing.length % PALETTE.length]!;
  return { key, visible: true, style: { color, width: 1.5, opacity: 1 } };
}

/** `layers` with the layer `key` moved `delta` places (positive: towards the top). */
export function moveLayer(layers: readonly Layer[], key: string, delta: number): Layer[] {
  const from = layers.findIndex((layer) => layer.key === key);
  if (from < 0) return [...layers];
  const to = Math.max(0, Math.min(layers.length - 1, from + delta));
  const moved = [...layers];
  const [layer] = moved.splice(from, 1);
  moved.splice(to, 0, layer!);
  return moved;
}

/** Overlays of one source, drawn together in one style. */
export interface SceneLayer {
  key: string;
  /** The node path (`outputPath`) that produced the value. */
  path: string;
  style: LayerStyle;
  overlays: Overlay[];
  /** Drawn because its node is selected, not because it is a layer. */
  selection: boolean;
}

export interface SceneOptions {
  /** Draws nothing at all (layers keep their own visibility). */
  hidden: boolean;
  /** Multiplies every layer's opacity. */
  opacity: number;
}

/**
 * What the viewer draws, bottom first: the visible layers in their order,
 * then the selected node's outputs that are no layer.
 */
export function sceneOf(values: readonly RunValue[], layers: readonly Layer[], selectedPath: string | null, options: SceneOptions): SceneLayer[] {
  if (options.hidden) return [];
  const byKey = new Map(values.map((value) => [value.key, value]));
  const scene: SceneLayer[] = [];
  const add = (value: RunValue, style: LayerStyle, selection: boolean) => {
    const overlays = value.output.overlays ?? [];
    if (overlays.length === 0) return;
    scene.push({ key: value.key, path: value.path, style: { ...style, opacity: style.opacity * options.opacity }, overlays, selection });
  };
  for (const layer of layers) {
    const value = byKey.get(layer.key);
    if (value && layer.visible) add(value, layer.style, false);
  }
  const layered = new Set(layers.map((layer) => layer.key));
  for (const value of values) {
    if (value.path === selectedPath && !layered.has(value.key)) add(value, SELECTION_STYLE, true);
  }
  return scene;
}

/** Maps a point of an overlay's frame to the screen. */
type ToScreen = (x: number, y: number) => [number, number];

function toSegment(px: number, py: number, [ax, ay]: [number, number], [bx, by]: [number, number]): number {
  const [dx, dy] = [bx - ax, by - ay];
  const length = dx * dx + dy * dy;
  const t = length === 0 ? 0 : Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / length));
  return Math.hypot(px - (ax + t * dx), py - (ay + t * dy));
}

/**
 * Screen distance from (px, py) to what `shape` draws; `unit` is screen
 * pixels per unit of the frame. Text counts from the point it is anchored at.
 */
export function shapeDistance(shape: Shape, map: ToScreen, unit: number, px: number, py: number): number {
  switch (shape.kind) {
    case 'point':
    case 'label': {
      const [x, y] = map(shape.x, shape.y);
      return Math.hypot(px - x, py - y);
    }
    case 'polyline': {
      const points = shape.points.map(([x, y]) => map(x, y));
      if (points.length === 1) return Math.hypot(px - points[0]![0], py - points[0]![1]);
      let best = Infinity;
      const segments = shape.closed ? points.length : points.length - 1;
      for (let i = 0; i < segments; i++) best = Math.min(best, toSegment(px, py, points[i]!, points[(i + 1) % points.length]!));
      return best;
    }
    case 'circle': {
      const [x, y] = map(shape.x, shape.y);
      return Math.abs(Math.hypot(px - x, py - y) - shape.radius * unit);
    }
    case 'line': {
      const [x, y] = map(shape.x, shape.y);
      const [ax, ay] = map(shape.x + shape.dx, shape.y + shape.dy);
      const [dx, dy] = [ax - x, ay - y];
      const length = Math.hypot(dx, dy);
      return length === 0 ? Math.hypot(px - x, py - y) : Math.abs((px - x) * dy - (py - y) * dx) / length;
    }
    case 'axes': {
      const origin = map(shape.x, shape.y);
      const length = shape.length * unit;
      return Math.min(
        ...[shape.angle, shape.angle + Math.PI / 2].map((angle) =>
          toSegment(px, py, origin, [origin[0] + Math.cos(angle) * length, origin[1] + Math.sin(angle) * length]),
        ),
      );
    }
  }
}

/**
 * The topmost layer of `scene` with a shape within `tolerance` screen
 * pixels of (px, py), or `null`. Only overlays `drawn(overlay)` count.
 */
export function hitScene(
  scene: readonly SceneLayer[],
  drawn: (overlay: Overlay) => boolean,
  map: ToScreen,
  unit: number,
  px: number,
  py: number,
  tolerance = 5,
): SceneLayer | null {
  for (let i = scene.length - 1; i >= 0; i--) {
    const layer = scene[i]!;
    for (const overlay of layer.overlays) {
      if (!drawn(overlay)) continue;
      if (overlay.shapes.some((shape) => shapeDistance(shape, map, unit, px, py) <= tolerance)) return layer;
    }
  }
  return null;
}
