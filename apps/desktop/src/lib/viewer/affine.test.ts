import { describe, expect, it } from 'vitest';
import { IDENTITY, apply, compose, inverse, meanScale } from './affine';

describe('affine maps', () => {
  it('compose, invert and scale', () => {
    const m = compose({ ...IDENTITY, a: 2, d: 2 }, { ...IDENTITY, tx: 5, ty: 7 });
    expect(apply(m, 1, 1)).toEqual([7, 9]);
    expect(apply(inverse(m)!, 7, 9)).toEqual([1, 1]);
    expect(meanScale(m)).toBe(2);
    expect(inverse({ ...IDENTITY, a: 0 })).toBeNull();
  });
});
