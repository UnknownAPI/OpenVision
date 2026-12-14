// Colours as a person picks them (hue, saturation, brightness) and as they are
// stored (`#rrggbb`).

/** Hue in degrees, saturation and brightness from 0 to 1. */
export interface Hsv {
  h: number;
  s: number;
  v: number;
}

/** `#rrggbb` of `#abc`, `abc`, `#AABBCC` or `rgb(…)`; null when it is no colour. */
export function hexOf(text: string): string | null {
  const said = text.trim().toLowerCase();
  const short = /^#?([0-9a-f])([0-9a-f])([0-9a-f])$/.exec(said);
  if (short) return `#${short.slice(1).map((c) => c + c).join('')}`;
  const full = /^#?([0-9a-f]{6})$/.exec(said);
  if (full) return `#${full[1]}`;
  const three = /^(?:rgb\()?\s*(\d{1,3})[\s,]+(\d{1,3})[\s,]+(\d{1,3})\s*\)?$/.exec(said);
  const rgb = three?.slice(1).map(Number);
  return rgb && rgb.every((c) => c <= 255) ? hexOfRgb(rgb) : null;
}
export const rgbOf = (hex: string): [number, number, number] => [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16)) as [number, number, number];
export const hexOfRgb = (rgb: readonly number[]): string => `#${rgb.map((c) => Math.round(c).toString(16).padStart(2, '0')).join('')}`;

export function hsvOf(hex: string): Hsv {
  const [r, g, b] = rgbOf(hex).map((c) => c / 255) as [number, number, number];
  const most = Math.max(r, g, b);
  const span = most - Math.min(r, g, b);
  const turn = span === 0 ? 0 : most === r ? ((g - b) / span + 6) % 6 : most === g ? (b - r) / span + 2 : (r - g) / span + 4;
  return { h: turn * 60, s: most === 0 ? 0 : span / most, v: most };
}
export function hexOfHsv({ h, s, v }: Hsv): string {
  const part = (n: number) => {
    const k = (n + h / 60) % 6;
    return 255 * (v - v * s * Math.max(0, Math.min(k, 4 - k, 1)));
  };
  return hexOfRgb([part(5), part(3), part(1)]);
}
