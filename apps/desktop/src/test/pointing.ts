import type { ViewTransform } from '$lib/viewer/transform';

/** The image's corner in the corner of the canvas, enlarged. */
export const actualTransform = (scale: number): ViewTransform => ({ scale, x: 0, y: 0 });
