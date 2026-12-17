// What the viewer says and offers while a shape is drawn or changed. It works
// on the primitives the backend sends (`Shape`), so it is the same for every
// type of value and for those of extensions: nothing here knows a type.

import type { Handle } from '$lib/bindings/Handle';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Point } from './constrain';
import type { ToScreen } from './draw';
import { shapeDistance } from './layers';

const round = (v: number, digits = 1) => Number(v.toFixed(digits)).toString();
const length = (v: number) => `${round(v)} px`;
/** Degrees as the image shows them: its y axis points down. */
const degrees = (dx: number, dy: number) => `${round((Math.atan2(dy, dx) * 180) / Math.PI)}°`;
const apart = (a: Point, b: Point) => Math.hypot(b[0] - a[0], b[1] - a[1]);

/**
 * The sizes of a value as it is drawn now: width, height and angle of a
 * rectangle, diameters of circles, length and angle of a segment, the area of a
 * polygon. `null` where there is nothing to say but where it is.
 */
export function dimensions(overlays: readonly Overlay[]): string | null {
  const shapes = overlays.flatMap((overlay) => overlay.shapes);
  const circles = shapes.filter((shape) => shape.kind === 'circle');
  if (circles.length > 0) return circles.map((circle) => `⌀ ${length(2 * circle.radius)}`).join(' · ');
  const line = shapes.find((shape) => shape.kind === 'polyline' && shape.points.length > 1);
  if (line?.kind === 'polyline') {
    const { points, closed } = line;
    const [a, b, c, d] = points as Point[];
    if (points.length === 2) return `${length(apart(a!, b!))} · ${degrees(b![0] - a![0], b![1] - a![1])}`;
    if (!closed) return length(points.slice(1).reduce((sum, p, i) => sum + apart(points[i]!, p), 0));
    if (points.length === 4) {
      const [w, h] = [apart(a!, b!), apart(b!, c!)];
      const square = Math.abs((b![0] - a![0]) * (c![0] - b![0]) + (b![1] - a![1]) * (c![1] - b![1])) <= 1e-6 * Math.max(1, w * h);
      const parallel = Math.abs(a![0] + c![0] - b![0] - d![0]) + Math.abs(a![1] + c![1] - b![1] - d![1]) <= 1e-6 * Math.max(1, w + h);
      if (square && parallel) {
        const turned = Math.abs(b![1] - a![1]) > 1e-6 * Math.max(1, w);
        return `${round(w)} × ${length(h)}${turned ? ` · ${degrees(b![0] - a![0], b![1] - a![1])}` : ''}`;
      }
    }
    const twice = points.reduce((sum, [x, y], i) => {
      const [nx, ny] = points[(i + 1) % points.length]!;
      return sum + x * ny - nx * y;
    }, 0);
    return `${points.length} corners · ${round(Math.abs(twice) / 2)} px²`;
  }
  const axes = shapes.find((shape) => shape.kind === 'axes');
  if (axes?.kind === 'axes') return `${round((axes.angle * 180) / Math.PI)}°`;
  return null;
}

/** The points of shapes worth catching: corners, ends, centres. */
export function anchors(overlays: readonly Overlay[]): Point[] {
  return overlays.flatMap((overlay) =>
    overlay.shapes.flatMap((shape): Point[] => {
      if (shape.kind === 'polyline') return shape.points;
      return shape.kind === 'label' || shape.kind === 'line' ? [] : [[shape.x, shape.y]];
    }),
  );
}

/** The nearest of `points` within `reach` screen pixels of the screen point (px, py), or null. */
export function caught(points: readonly Point[], map: ToScreen, px: number, py: number, reach = 12): Point | null {
  let best: Point | null = null;
  let least = reach;
  for (const point of points) {
    const [x, y] = map(point[0], point[1]);
    const distance = Math.hypot(x - px, y - py);
    if (distance <= least) [best, least] = [point, distance];
  }
  return best;
}

/** Stands for the whole of a value that has no handle for all of it (a polygon). */
export const WHOLE = '';

/**
 * The handle that moves the whole value whose outline is under (px, py); one
 * named {@link WHOLE} at `at` when the value can be changed but has none.
 */
export function outlineAt(overlays: readonly Overlay[], map: ToScreen, unit: number, px: number, py: number, at: Point, reach = 5): Handle | null {
  for (const overlay of overlays) {
    const move = overlay.handles?.find((handle) => handle.role === 'move');
    if (!overlay.handles?.length) continue;
    if (overlay.shapes.some((shape) => shape.kind !== 'label' && shapeDistance(shape, map, unit, px, py) <= reach)) return move ?? { id: WHOLE, name: 'the whole', x: at[0], y: at[1], role: 'move' };
  }
  return null;
}

/** The pointer over a handle at `at`: which way it goes. `middle` is the middle of its shape; both on the screen. */
export function cursorOf(handle: Handle, at: Point, middle: Point | null): string {
  switch (handle.role) {
    case 'rotate':
      return 'grab';
    case 'insert':
      return 'copy';
    case 'resize': {
      if (!middle) return 'crosshair';
      const eighth = Math.round(Math.atan2(at[1] - middle[1], at[0] - middle[0]) / (Math.PI / 4));
      return ['ew-resize', 'nwse-resize', 'ns-resize', 'nesw-resize'][((eighth % 4) + 4) % 4]!;
    }
    default:
      return 'move';
  }
}
