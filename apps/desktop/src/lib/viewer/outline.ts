// What is said of a shape while its corners are clicked one after the other.
import type { Overlay } from '$lib/bindings/Overlay';
import type { Point } from './constrain';

const side = (a: Point, b: Point, c: Point) => Math.sign((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]));

/** Whether the inner parts of two edges cross; touching is not crossing. */
export function cross(a: Point, b: Point, c: Point, d: Point): boolean {
  return side(a, b, c) * side(a, b, d) < 0 && side(c, d, a) * side(c, d, b) < 0;
}

/** Whether an edge from the last of `points` to `to` would cross one that is there. */
export function crosses(points: readonly Point[], to: Point): boolean {
  const last = points[points.length - 1];
  return last !== undefined && points.slice(1, -1).some((p, i) => cross(points[i]!, p, last, to));
}

/**
 * Whether a closed outline among the shapes crosses itself: it has no inside
 * that is meant. Beyond `most` corners it is not looked at while a hand moves.
 */
export function tangled(overlay: Pick<Overlay, 'shapes'> | null | undefined, most = 400): boolean {
  return (overlay?.shapes ?? []).some((shape) => {
    if (shape.kind !== 'polyline' || !shape.closed || shape.points.length < 4 || shape.points.length > most) return false;
    const p = shape.points as Point[];
    return p.some((a, i) => p.some((c, k) => k > i && cross(a, p[(i + 1) % p.length]!, c, p[(k + 1) % p.length]!)));
  });
}
