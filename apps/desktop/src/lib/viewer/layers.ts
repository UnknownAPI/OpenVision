// Overlay layers: which run values the viewer draws, in which order and
// style. Layers are presentation state of this window only — never part of
// the workflow or its layout — so hiding or restyling overlays cannot change
// what a workflow computes. The overlays themselves come from the backend.

import type { Overlay } from '$lib/bindings/Overlay';
import type { LineStyle } from '$lib/bindings/LineStyle';
import type { Shape } from '$lib/bindings/Shape';
import type { RunValue } from './overlays';

export interface LayerStyle {
  /** CSS colour of strokes, fills and text. */
  color: string;
  /** Stroke width in screen pixels: lines stay this thin at any zoom. */
  width: number;
  /** 0 (invisible) to 1. */
  opacity: number;
  /** How lines are stroked; a style the workflow set wins. */
  line?: LineStyle;
  /** Closed shapes are filled, translucent; a style the workflow set wins. */
  fill?: boolean;
  /**
   * Text is drawn: the overlay's label, label shapes and axis names (absent:
   * yes). With many items the same label repeats on each one (showcase: 19
   * capsules); the shapes stay.
   */
  labels?: boolean;
}

export interface Layer {
  /** The run value it draws (`valueKey`). */
  key: string;
  visible: boolean;
  style: LayerStyle;
  /** The group it belongs to (empty: none): a group is shown or hidden as a whole. */
  group: string;
  /** A locked layer is drawn but never picked by a click. */
  locked: boolean;
}

/** Colours given to new layers in turn. */
export const PALETTE = ['#22d3ee', '#a3e635', '#f472b6', '#fb923c', '#a78bfa', '#34d399'];

/** How the selected node's outputs are drawn when they are no layer of their own. */
export const SELECTION_STYLE: LayerStyle = { color: '#22d3ee', width: 1.5, opacity: 1 };

/** A new layer for `key`, coloured differently from the layers that exist. */
export function newLayer(key: string, existing: readonly Layer[]): Layer {
  const used = new Set(existing.map((layer) => layer.style.color));
  const color = PALETTE.find((c) => !used.has(c)) ?? PALETTE[existing.length % PALETTE.length]!;
  return { key, visible: true, style: { color, width: 1.5, opacity: 1 }, group: '', locked: false };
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
  /** Not picked by a click. */
  locked: boolean;
  /** The list item each overlay was drawn from (`OutputView.overlay_items`). */
  items?: (number | null)[];
  /** The emphasised item's overlays, drawn on top. */
  emphasis?: boolean;
}

export interface SceneOptions {
  /** Draws nothing at all (layers keep their own visibility). */
  hidden: boolean;
  /** Multiplies every layer's opacity. */
  opacity: number;
  /** Groups whose layers are not drawn. */
  hiddenGroups?: readonly string[];
  /** The list item of a run value drawn emphasised on top (ADR 0059). */
  emphasis?: { key: string; item: number } | null;
  /** Draws no text on any layer (each layer keeps its own switch). */
  hideLabels?: boolean;
}

/** How an emphasised item is drawn: above everything, thick and amber. */
export const EMPHASIS_STYLE: LayerStyle = { color: '#facc15', width: 3, opacity: 1 };

/**
 * What the viewer draws, bottom first: the visible layers in their order,
 * then the selected node's outputs that are no layer.
 */
export function sceneOf(values: readonly RunValue[], layers: readonly Layer[], selectedPath: string | null, options: SceneOptions): SceneLayer[] {
  if (options.hidden) return [];
  const byKey = new Map(values.map((value) => [value.key, value]));
  const scene: SceneLayer[] = [];
  const emphasised: SceneLayer[] = [];
  const add = (value: RunValue, style: LayerStyle, selection: boolean, locked: boolean) => {
    const overlays = value.output.overlays ?? [];
    if (overlays.length === 0) return;
    const items = value.output.overlay_items;
    const labels = !options.hideLabels && style.labels !== false;
    scene.push({ key: value.key, path: value.path, style: { ...style, opacity: style.opacity * options.opacity, labels }, overlays, selection, locked, items: items ?? undefined });
    const e = options.emphasis;
    if (e && e.key === value.key && items) {
      const chosen = overlays.filter((_, i) => items[i] === e.item);
      if (chosen.length > 0 && !emphasised.some((l) => l.key === value.key))
        emphasised.push({ key: value.key, path: value.path, style: EMPHASIS_STYLE, overlays: chosen, selection: true, locked: true, items: chosen.map(() => e.item), emphasis: true });
    }
  };
  const hiddenGroups = new Set(options.hiddenGroups ?? []);
  for (const layer of layers) {
    const value = byKey.get(layer.key);
    if (value && layer.visible && !hiddenGroups.has(layer.group)) add(value, layer.style, false, layer.locked);
  }
  const layered = new Set(layers.map((layer) => layer.key));
  for (const value of values) {
    if (value.path === selectedPath && !layered.has(value.key)) add(value, SELECTION_STYLE, true, false);
  }
  return [...scene, ...emphasised];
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
    if (layer.locked) continue;
    for (const overlay of layer.overlays) {
      if (!drawn(overlay)) continue;
      if (overlay.shapes.some((shape) => shapeDistance(shape, map, unit, px, py) <= tolerance)) return layer;
    }
  }
  return null;
}

/**
 * Like `hitScene`, with the list item of the overlay that was hit when its
 * value is a list of drawn items (`null` otherwise).
 */
export function hitSceneItem(
  scene: readonly SceneLayer[],
  drawn: (overlay: Overlay) => boolean,
  map: ToScreen,
  unit: number,
  px: number,
  py: number,
  tolerance = 5,
): { layer: SceneLayer; item: number | null } | null {
  for (let i = scene.length - 1; i >= 0; i--) {
    const layer = scene[i]!;
    if (layer.locked) continue;
    for (const [o, overlay] of layer.overlays.entries()) {
      if (!drawn(overlay)) continue;
      if (overlay.shapes.some((shape) => shapeDistance(shape, map, unit, px, py) <= tolerance)) return { layer, item: layer.items?.[o] ?? null };
    }
  }
  return null;
}

/** The groups of `layers`, in the order they first appear; layers without a group are in none. */
export function groupsOf(layers: readonly Layer[]): string[] {
  return [...new Set(layers.map((layer) => layer.group).filter((group) => group !== ''))];
}

/** The layers whose key or group contains `text` (any letter case); all for empty text. */
export function filterLayers(layers: readonly Layer[], text: string): Layer[] {
  const wanted = text.trim().toLowerCase();
  if (wanted === '') return [...layers];
  return layers.filter((layer) => layer.key.toLowerCase().includes(wanted) || layer.group.toLowerCase().includes(wanted));
}

/**
 * The picked layers after a click on `key` (`null`: on nothing). A click
 * picks one; with `additive` (Ctrl or Cmd held) it adds or removes one.
 */
export function pickLayers(picked: readonly string[], key: string | null, additive: boolean): string[] {
  if (!additive) return key === null ? [] : [key];
  if (key === null) return [...picked];
  return picked.includes(key) ? picked.filter((k) => k !== key) : [...picked, key];
}

/**
 * How the overlays look at once: which layers there are and are drawn, in
 * which style, which groups are hidden, whether text is drawn and how opaque
 * everything is. Applying one is a single gesture. Saved ones belong to the
 * workflow's place in this window (`shell/kept.ts`), never to the workflow
 * file or its layout.
 */
export interface LayerPreset {
  name: string;
  layers: Layer[];
  hiddenGroups: string[];
  labelsHidden: boolean;
  opacity: number;
}

/** What a preset sets, without its name. */
export type LayerLook = Omit<LayerPreset, 'name'>;

/** The presets every workflow has; they act on the layers there are. */
export const BUILT_IN_PRESETS = ['Everything', 'Shapes only'] as const;
export type BuiltInPreset = (typeof BUILT_IN_PRESETS)[number];

/** What a built-in preset makes of `layers`: every layer and group drawn, with text or without. */
export function builtInLook(name: BuiltInPreset, layers: readonly Layer[]): LayerLook {
  return {
    layers: layers.map((layer) => ({ ...layer, visible: true })),
    hiddenGroups: [],
    labelsHidden: name === 'Shapes only',
    opacity: 1,
  };
}

/** A copy of what is shown now, under `name`. */
export function presetOf(name: string, look: LayerLook): LayerPreset {
  return {
    name: name.trim(),
    layers: look.layers.map((layer) => ({ ...layer, style: { ...layer.style } })),
    hiddenGroups: [...look.hiddenGroups],
    labelsHidden: look.labelsHidden,
    opacity: look.opacity,
  };
}

const sameLayers = (a: readonly Layer[], b: readonly Layer[]) => JSON.stringify(a) === JSON.stringify(b);

/** The name of the preset (built-in first, then saved) that `look` is exactly, or null. */
export function matchingPreset(look: LayerLook, saved: readonly LayerPreset[]): string | null {
  const same = (other: LayerLook) =>
    sameLayers(look.layers, other.layers) &&
    look.labelsHidden === other.labelsHidden &&
    look.opacity === other.opacity &&
    [...look.hiddenGroups].sort().join('\n') === [...other.hiddenGroups].sort().join('\n');
  if (look.layers.length > 0) for (const name of BUILT_IN_PRESETS) if (same(builtInLook(name, look.layers))) return name;
  return saved.find((preset) => same(preset))?.name ?? null;
}

/** `saved` with `preset` in it: one of the same name is replaced; a built-in name is refused (null). */
export function savePreset(saved: readonly LayerPreset[], preset: LayerPreset): LayerPreset[] | null {
  if (preset.name === '' || (BUILT_IN_PRESETS as readonly string[]).includes(preset.name)) return null;
  const at = saved.findIndex((other) => other.name === preset.name);
  return at < 0 ? [...saved, preset] : saved.map((other, i) => (i === at ? preset : other));
}

/** One thing a click can pick: a layer, and the list item its overlay was drawn from (null: the whole value). */
export interface Candidate {
  key: string;
  path: string;
  item: number | null;
}

/**
 * Everything drawn within `tolerance` screen pixels of (px, py), topmost
 * first, each layer item once. Overlapping instances are all here, so that a
 * click can offer the others rather than always taking the top one.
 */
export function hitSceneItems(
  scene: readonly SceneLayer[],
  drawn: (overlay: Overlay) => boolean,
  map: ToScreen,
  unit: number,
  px: number,
  py: number,
  tolerance = 5,
): Candidate[] {
  const found: Candidate[] = [];
  const seen = new Set<string>();
  for (let i = scene.length - 1; i >= 0; i--) {
    const layer = scene[i]!;
    if (layer.locked || layer.emphasis) continue;
    for (let o = layer.overlays.length - 1; o >= 0; o--) {
      const overlay = layer.overlays[o]!;
      if (!drawn(overlay)) continue;
      if (!overlay.shapes.some((shape) => shapeDistance(shape, map, unit, px, py) <= tolerance)) continue;
      const item = layer.items?.[o] ?? null;
      const id = `${layer.key}#${item}`;
      if (seen.has(id)) continue;
      seen.add(id);
      found.push({ key: layer.key, path: layer.path, item });
    }
  }
  return found;
}

/**
 * Which of `candidates` a click takes: the first, unless the click repeats
 * one on the same things (`previous`: what the last click there offered and
 * took), then the one after the last taken, round again after the last.
 */
export function cycle(candidates: readonly Candidate[], previous: { candidates: readonly Candidate[]; taken: number } | null): number {
  if (candidates.length === 0) return -1;
  const same =
    previous !== null &&
    previous.candidates.length === candidates.length &&
    previous.candidates.every((c, i) => c.key === candidates[i]!.key && c.item === candidates[i]!.item);
  return same ? (previous.taken + 1) % candidates.length : 0;
}
