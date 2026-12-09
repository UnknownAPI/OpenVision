// Constraints a modifier puts on the pointer while a handle is dragged or a
// value is drawn. They act on where the pointer is, never on the value: the
// type's move or creation function still computes the value from the
// constrained point, so a constrained edit is the same backend edit as a
// free one. The same rules hold for every type (they come from a handle's
// role, not from the type).

import type { HandleRole } from '$lib/bindings/HandleRole';

export type Point = [number, number];

/** Angle steps of a constrained rotation and of a constrained drawing drag. */
export const ANGLE_STEP = Math.PI / 12;
const DIAGONAL_STEP = Math.PI / 4;

function snapAngle(from: Point, to: Point, step: number): Point {
  const dx = to[0] - from[0];
  const dy = to[1] - from[1];
  const length = Math.hypot(dx, dy);
  if (length === 0) return to;
  const angle = Math.round(Math.atan2(dy, dx) / step) * step;
  // Rounded so that a snapped axis is exactly an axis.
  const round = (v: number) => Math.round(v * 1e9) / 1e9;
  return [round(from[0] + length * Math.cos(angle)), round(from[1] + length * Math.sin(angle))];
}

/**
 * Where a handle with `role`, grabbed at `start`, goes for a pointer at `to`
 * with the constraint modifier held. `anchor` is the overlay's `move`
 * handle, if it has one:
 *
 * - `move`, `vertex`: along the axis it moved most along from `start`;
 * - `resize`: along the line from the anchor through `start` (proportions kept);
 * - `rotate`: about the anchor in steps of {@link ANGLE_STEP};
 * - `insert`, no role: not constrained.
 */
export function constrainHandle(role: HandleRole | undefined, start: Point, anchor: Point | null, to: Point): Point {
  switch (role) {
    case 'move':
    case 'vertex':
      return Math.abs(to[0] - start[0]) >= Math.abs(to[1] - start[1]) ? [to[0], start[1]] : [start[0], to[1]];
    case 'resize': {
      if (!anchor) return to;
      const ux = start[0] - anchor[0];
      const uy = start[1] - anchor[1];
      const length2 = ux * ux + uy * uy;
      if (length2 === 0) return to;
      const t = ((to[0] - anchor[0]) * ux + (to[1] - anchor[1]) * uy) / length2;
      return [anchor[0] + t * ux, anchor[1] + t * uy];
    }
    case 'rotate':
      return anchor ? snapAngle(anchor, to, ANGLE_STEP) : to;
    default:
      return to;
  }
}

/**
 * The end of a drawing drag from `from` with the constraint modifier held:
 * the direction snaps to multiples of 45° (a segment along an axis or a
 * diagonal; a rectangle dragged corner to corner becomes a square).
 */
export function constrainDrawing(from: Point, to: Point): Point {
  return snapAngle(from, to, DIAGONAL_STEP);
}

/** The point `step` image pixels from `at` in the direction of an arrow key, or null for another key. */
export function nudge(at: Point, key: string, step: number): Point | null {
  const directions: Record<string, Point> = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] };
  const d = directions[key];
  return d ? [at[0] + d[0] * step, at[1] + d[1] * step] : null;
}
