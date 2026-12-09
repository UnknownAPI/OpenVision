// Affine maps of the plane (`ov_core::Affine2`): the pixel mappings of
// images. The backend decides what they mean (`relate_images`,
// `image_calibration`); this only applies them.

import type { Affine2 } from '$lib/bindings/Affine2';

export const IDENTITY: Affine2 = { a: 1, b: 0, c: 0, d: 1, tx: 0, ty: 0 };

export function apply(m: Affine2, x: number, y: number): [number, number] {
  return [m.a * x + m.b * y + m.tx, m.c * x + m.d * y + m.ty];
}

/** The inverse map, or null if the map collapses the plane. */
export function inverse(m: Affine2): Affine2 | null {
  const det = m.a * m.d - m.b * m.c;
  if (!Number.isFinite(det) || det === 0) return null;
  const a = m.d / det;
  const b = -m.b / det;
  const c = -m.c / det;
  const d = m.a / det;
  return { a, b, c, d, tx: -(a * m.tx + b * m.ty), ty: -(c * m.tx + d * m.ty) };
}

/** `first` followed by `next` (not named `then`: a module exporting `then` is a thenable and cannot be imported dynamically). */
export function compose(first: Affine2, next: Affine2): Affine2 {
  return {
    a: next.a * first.a + next.b * first.c,
    b: next.a * first.b + next.b * first.d,
    c: next.c * first.a + next.d * first.c,
    d: next.c * first.b + next.d * first.d,
    tx: next.a * first.tx + next.b * first.ty + next.tx,
    ty: next.c * first.tx + next.d * first.ty + next.ty,
  };
}

/** √|det|: lengths scale by this on average. */
export function meanScale(m: Affine2): number {
  return Math.sqrt(Math.abs(m.a * m.d - m.b * m.c));
}
