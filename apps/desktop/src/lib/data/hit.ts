// What is under the pointer, from the shapes the service sends: no
// geometry type is known here.

import type { DrawnAnnotation } from '$lib/bindings/data/DrawnAnnotation';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Shape } from '$lib/bindings/Shape';

export type Point = [number, number];

function toSegment(p: Point, a: Point, b: Point): number {
  const [dx, dy] = [b[0] - a[0], b[1] - a[1]];
  const length2 = dx * dx + dy * dy;
  const t = length2 === 0 ? 0 : Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length2));
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
}

function edges(points: readonly Point[], closed: boolean): [Point, Point][] {
  const all: [Point, Point][] = points.slice(1).map((p, i) => [points[i]!, p]);
  if (closed && points.length > 2) all.push([points[points.length - 1]!, points[0]!]);
  return all;
}

function crossings(p: Point, points: readonly Point[]): number {
  let n = 0;
  for (const [a, b] of edges(points, true)) {
    if (a[1] > p[1] !== b[1] > p[1] && p[0] < a[0] + ((p[1] - a[1]) / (b[1] - a[1])) * (b[0] - a[0])) n += 1;
  }
  return n;
}

function areaOf(points: readonly Point[]): number {
  return Math.abs(edges(points, true).reduce((sum, [a, b]) => sum + a[0] * b[1] - b[0] * a[1], 0)) / 2;
}

/** The distance from `p` to what a shape draws. */
function distance(shape: Shape, p: Point): number {
  switch (shape.kind) {
    case 'polyline': {
      const all = edges(shape.points, shape.closed);
      const first = shape.points[0];
      return all.length > 0 ? Math.min(...all.map(([a, b]) => toSegment(p, a, b))) : first ? Math.hypot(p[0] - first[0], p[1] - first[1]) : Infinity;
    }
    case 'circle':
      return Math.abs(Math.hypot(p[0] - shape.x, p[1] - shape.y) - shape.radius);
    case 'line': {
      const length = Math.hypot(shape.dx, shape.dy);
      return length === 0 ? Infinity : Math.abs((p[0] - shape.x) * shape.dy - (p[1] - shape.y) * shape.dx) / length;
    }
    default:
      return Math.hypot(p[0] - shape.x, p[1] - shape.y);
  }
}

/** Distance of `p` and the area it is inside of; `null`: neither near nor inside. */
export function touches(overlay: Overlay, p: Point, reach: number): { distance: number; area: number } | null {
  let nearest = Infinity;
  let inside = 0;
  let area = 0;
  for (const shape of overlay.shapes) {
    nearest = Math.min(nearest, distance(shape, p));
    if (shape.kind === 'polyline' && shape.closed) {
      inside += crossings(p, shape.points);
      area += areaOf(shape.points);
    } else if (shape.kind === 'circle' && Math.hypot(p[0] - shape.x, p[1] - shape.y) < shape.radius) {
      inside += 1;
      area += Math.PI * shape.radius ** 2;
    }
  }
  if (nearest <= reach) return { distance: nearest, area: 0 };
  // An even number of outlines around it: a hole.
  return inside % 2 === 1 ? { distance: reach, area } : null;
}

/** The annotation at `p`: one whose outline is near, or else the smallest around it. */
export function annotationAt(annotations: readonly DrawnAnnotation[], p: Point, reach: number): string | null {
  let best: { id: string; distance: number; area: number } | null = null;
  for (const a of annotations) {
    const hit = a.overlay ? touches(a.overlay, p, reach) : null;
    if (hit && (!best || hit.area < best.area || (hit.area === best.area && hit.distance <= best.distance))) best = { id: a.id, ...hit };
  }
  return best?.id ?? null;
}

/** Whether all an overlay draws lies in the rectangle between two corners. */
export function within(overlay: Overlay, a: Point, b: Point): boolean {
  const [x0, x1] = [Math.min(a[0], b[0]), Math.max(a[0], b[0])];
  const [y0, y1] = [Math.min(a[1], b[1]), Math.max(a[1], b[1])];
  const inside = (x: number, y: number, r = 0) => x - r >= x0 && x + r <= x1 && y - r >= y0 && y + r <= y1;
  const drawn = overlay.shapes.filter((s) => s.kind !== 'label');
  return drawn.length > 0 && drawn.every((s) => (s.kind === 'polyline' ? s.points.every(([x, y]) => inside(x, y)) : inside(s.x, s.y, s.kind === 'circle' ? s.radius : 0)));
}

/** The same overlay elsewhere: what dragging an annotation shows until it is dropped. */
export function shifted(overlay: Overlay, dx: number, dy: number): Overlay {
  const shapes = overlay.shapes.map((s): Shape => (s.kind === 'polyline' ? { ...s, points: s.points.map(([x, y]) => [x + dx, y + dy]) } : { ...s, x: s.x + dx, y: s.y + dy }));
  return { ...overlay, shapes, handles: (overlay.handles ?? []).map((h) => ({ ...h, x: h.x + dx, y: h.y + dy })) };
}

/**
 * Where a point goes when it snaps: to a handle of another annotation
 * within `reach`, or else to the nearest corner between pixels.
 */
export function snapped(p: Point, others: readonly DrawnAnnotation[], reach: number, pixels: boolean): Point {
  let best: Point | null = null;
  let near = reach;
  for (const a of others) {
    for (const h of a.overlay?.handles ?? []) {
      const d = Math.hypot(h.x - p[0], h.y - p[1]);
      if (d <= near) [best, near] = [[h.x, h.y], d];
    }
  }
  return best ?? (pixels ? [Math.round(p[0]), Math.round(p[1])] : p);
}
