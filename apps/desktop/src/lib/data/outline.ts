// What is said of a shape while its corners are clicked one after the other.
import type { Point } from './hit';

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
