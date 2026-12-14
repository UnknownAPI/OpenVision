// View geometry of the image viewer. `screen = image * scale + offset`.

import type { Preview } from '$lib/backend/preview';

export interface ViewTransform {
  scale: number;
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

export const MIN_SCALE = 0.02;
export const MAX_SCALE = 256;
/** The whole of a very small picture is shown no larger than this: there is always a closer look. */
export const FIT_SCALE = 64;

/**
 * Centres an image of `scale` in the container. Given `ratio` (device
 * pixels per CSS pixel), the offset is a whole number of device pixels:
 * in a container of odd size, half a pixel would put every source pixel
 * across two device pixels at 100 %, and what is drawn would differ from
 * the readout.
 */
export function centered(container: Size, image: Size, scale: number, ratio?: number): ViewTransform {
  const snap = (v: number) => (ratio === undefined ? v : Math.round(v * ratio) / ratio);
  return {
    scale,
    x: snap((container.width - image.width * scale) / 2),
    y: snap((container.height - image.height * scale) / 2),
  };
}

/**
 * The largest scale at which the whole image is visible, centred. `below` is
 * left free at the bottom for what floats there, where there is room for it.
 */
export function fit(container: Size, image: Size, margin = 8, below = 0): ViewTransform {
  if (image.width <= 0 || image.height <= 0) return { scale: 1, x: 0, y: 0 };
  const free = container.height >= 4 * below ? { width: container.width, height: container.height - below } : container;
  const available = {
    width: Math.max(1, free.width - 2 * margin),
    height: Math.max(1, free.height - 2 * margin),
  };
  const scale = Math.min(available.width / image.width, available.height / image.height);
  return centered(free, image, Math.min(FIT_SCALE, Math.max(MIN_SCALE, scale)));
}

/** One step of every zoom: a key, a button, a notch of the wheel. */
export const ZOOM_STEP = 1.2;

/**
 * What a turn of the wheel zooms by, in every picture and every plot: one step
 * a notch, less for the finer turns of a touchpad. Two fingers pulled apart
 * arrive as small turns with Ctrl held and zoom as far as the fingers go.
 */
export function wheelFactor(event: Wheel, ratio?: number): number {
  const pixels = turned(event, ratio);
  if (pinched(event, ratio)) return Math.exp(-pixels / 100);
  return ZOOM_STEP ** (-Math.max(-300, Math.min(300, pixels)) / 100);
}

type Wheel = { deltaY: number; deltaMode?: number; ctrlKey?: boolean };

/**
 * How far the wheel was turned; a notch is 100. Chromium on Windows divides a
 * notch by the scale of the display (67 at 150 %, 50 at 200 %): what is whole
 * notches in pixels of the display is taken as that.
 */
export function turned(event: Wheel, ratio = globalThis.devicePixelRatio || 1): number {
  const pixels = event.deltaY * (event.deltaMode === 1 ? 33 : event.deltaMode === 2 ? 100 : 1);
  const whole = (v: number) => v !== 0 && Math.abs(v / 100 - Math.round(v / 100)) < 0.005;
  return !event.deltaMode && !whole(pixels) && whole(pixels * ratio) ? pixels * ratio : pixels;
}
/** Two fingers pulled apart on a touchpad, and not a wheel with Ctrl held. */
export const pinched = (event: Wheel, ratio?: number): boolean => event.ctrlKey === true && Math.abs(turned(event, ratio)) < 50;

/** Zooms by `factor`, keeping the image point under (px, py) in place. */
export function zoomAt(view: ViewTransform, px: number, py: number, factor: number): ViewTransform {
  const scale = Math.min(MAX_SCALE, Math.max(MIN_SCALE, view.scale * factor));
  const ratio = scale / view.scale;
  return { scale, x: px - (px - view.x) * ratio, y: py - (py - view.y) * ratio };
}

/** The image pixel under a screen point, or null outside the image. */
export function toImage(view: ViewTransform, image: Size, px: number, py: number): { x: number; y: number } | null {
  const x = Math.floor((px - view.x) / view.scale);
  const y = Math.floor((py - view.y) / view.scale);
  if (x < 0 || y < 0 || x >= image.width || y >= image.height) return null;
  return { x, y };
}

export interface PixelSample {
  /** Coordinates in the source image (differs from the preview if subsampled). */
  x: number;
  y: number;
  rgba: [number, number, number, number];
}

/** Reads the preview pixel (x, y) and reports it in source coordinates. */
export function samplePixel(preview: Preview, x: number, y: number): PixelSample | null {
  if (x < 0 || y < 0 || x >= preview.width || y >= preview.height) return null;
  const i = (y * preview.width + x) * 4;
  const p = preview.pixels;
  return {
    x: Math.floor((x * preview.sourceWidth) / preview.width),
    y: Math.floor((y * preview.sourceHeight) / preview.height),
    rgba: [p[i] ?? 0, p[i + 1] ?? 0, p[i + 2] ?? 0, p[i + 3] ?? 0],
  };
}
