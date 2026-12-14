// Pulling a number: how far the hand goes, and what that does to the value.
import type { NumberRange } from '$lib/bindings/NumberRange';

/** What held keys do to a step: ten times as far, or a tenth of it. */
export const factor = (event: { shiftKey: boolean; altKey: boolean }) => (event.shiftKey ? 10 : event.altKey ? 0.1 : 1);

/**
 * How much one pixel of the hand, or one press of an arrow, changes a number.
 * A range given by the port is crossed in about two hundred; otherwise the
 * number itself says how fine it is.
 */
export function stepOf(value: number, whole: boolean, range: NumberRange | null): number {
  const across = range !== null && range.min !== null && range.max !== null ? (range.max - range.min) / 200 : null;
  const size = Math.abs(value);
  const natural = across ?? (size === 0 ? 0.1 : size >= 10 && size < 1000 ? 1 : size / (size >= 1000 ? 100 : 10));
  const step = 10 ** Math.floor(Math.log10(natural) + 1e-9);
  return whole ? Math.max(1, Math.round(step)) : step;
}

/** The number at `raw`, on the grid of `step`, within the range. */
export function settle(raw: number, step: number, whole: boolean, range: NumberRange | null): number {
  const digits = whole ? 0 : Math.min(12, Math.max(0, Math.ceil(-Math.log10(step) - 1e-9)));
  return Number(limit(Number(raw.toFixed(digits)), range).toString());
}

export function limit(value: number, range: NumberRange | null): number {
  return Math.min(range?.max ?? Infinity, Math.max(range?.min ?? -Infinity, value));
}
