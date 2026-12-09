import { describe, expect, it } from 'vitest';

import { constrainDrawing, constrainHandle, nudge } from './constrain';

describe('constraints', () => {
  it('keeps a moved handle on the axis it moved most along', () => {
    expect(constrainHandle('move', [10, 10], null, [30, 14])).toEqual([30, 10]);
    expect(constrainHandle('vertex', [10, 10], null, [12, -20])).toEqual([10, -20]);
  });

  it('resizes along the line from the anchor, keeping proportions', () => {
    // A corner at (20, 10) of a rectangle centred on (0, 0): 2 : 1.
    const [x, y] = constrainHandle('resize', [20, 10], [0, 0], [41, 19]);
    expect(x / y).toBeCloseTo(2);
    expect(x).toBeCloseTo(40.4);
  });

  it('turns in fixed steps about the anchor and keeps the distance', () => {
    const [x, y] = constrainHandle('rotate', [10, 0], [0, 0], [10, 9]);
    expect(Math.atan2(y, x)).toBeCloseTo(Math.PI / 4);
    expect(Math.hypot(x, y)).toBeCloseTo(Math.hypot(10, 9));
  });

  it('leaves an insertion handle and a handle without a role free', () => {
    expect(constrainHandle('insert', [0, 0], [5, 5], [3, 7])).toEqual([3, 7]);
    expect(constrainHandle(undefined, [0, 0], null, [3, 7])).toEqual([3, 7]);
    // Without an anchor a resize or rotation is not constrained.
    expect(constrainHandle('resize', [0, 0], null, [3, 7])).toEqual([3, 7]);
  });

  it('snaps a drawing drag to axes and diagonals', () => {
    const [ax, ay] = constrainDrawing([0, 0], [10, 1]);
    expect(ax).toBeCloseTo(Math.hypot(10, 1));
    expect(ay).toBe(0);
    const [x, y] = constrainDrawing([5, 5], [15, 14]);
    expect(x - 5).toBeCloseTo(y - 5);
  });

  it('nudges by arrow keys in image pixels', () => {
    expect(nudge([4, 4], 'ArrowRight', 1)).toEqual([5, 4]);
    expect(nudge([4, 4], 'ArrowUp', 10)).toEqual([4, -6]);
    expect(nudge([4, 4], 'a', 1)).toBeNull();
  });
});
