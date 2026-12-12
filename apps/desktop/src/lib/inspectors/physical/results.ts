// Reading physical measurements (ADR 0065) from value summaries, by field
// name. Nothing here computes a result: numbers are only rounded to what
// their uncertainty carries.
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { field } from '$lib/inspectors/ai/results';

export interface Quantity {
  value: number;
  symbol: string;
}

/** A quantity field, through an optional; `null` when there is none. */
export function quantity(value: ValueSummary, name: string): Quantity | null {
  let v = field(value, name);
  if (typeof v === 'object' && v !== null && 'kind' in v && v.kind === 'optional') v = v.value ?? undefined;
  if (typeof v === 'object' && v !== null && 'kind' in v && v.kind === 'quantity') return { value: v.value, symbol: v.symbol };
  return null;
}

/** The items of a list field. */
export function items(value: ValueSummary, name: string): ValueSummary[] {
  const v = field(value, name);
  return typeof v === 'object' && v !== null && 'kind' in v && v.kind === 'list' ? v.items : [];
}

/** A number to two digits of its uncertainty `u`, or to five digits. */
export function rounded(value: number, u: number | null): string {
  if (u === null || !(u > 0)) return String(Number(value.toPrecision(6)));
  return value.toFixed(Math.min(9, Math.max(0, 1 - Math.floor(Math.log10(u)))));
}

/** `35.709 ± 0.059 mm`; `null` when there is no value. */
export function measured(value: ValueSummary): string | null {
  const v = quantity(value, 'value');
  if (v === null) return null;
  // The unit of both is the same: the backend gives them in one.
  const u = quantity(value, 'expanded');
  return `${rounded(v.value, u?.value ?? null)}${u ? ` ± ${rounded(u.value, u.value)}` : ''} ${v.symbol}`;
}

/** Colours beside the word, never instead of it. */
export const OUTCOME: Record<string, string> = {
  pass: 'text-success',
  fail: 'text-destructive',
  indeterminate: 'text-warning',
  invalid: 'text-destructive',
};
