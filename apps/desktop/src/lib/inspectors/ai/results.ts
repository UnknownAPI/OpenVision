// Reading AI result structures (ADR 0051–0054) from value summaries, by
// field name, for the result inspectors (ADR 0059). Nothing here computes a
// result: every number is the one the backend decoded.
import type { ValueSummary } from '$lib/bindings/ValueSummary';

/** The field `name` of a structure summary, or `undefined`. */
export function field(value: ValueSummary, name: string): ValueSummary | undefined {
  if (typeof value !== 'object' || value === null || !('kind' in value) || value.kind !== 'struct') return undefined;
  return value.fields.find((f) => f.name === name)?.value;
}

/** A field as a number (scalars and quantities), or `null`. */
export function num(value: ValueSummary, name: string): number | null {
  const v = field(value, name);
  if (typeof v === 'number') return v;
  if (typeof v === 'object' && v !== null && 'kind' in v) {
    if (v.kind === 'quantity') return v.value;
    if (v.kind === 'optional') return v.value === null ? null : typeof v.value === 'number' ? v.value : null;
  }
  return null;
}

/** A field as text: strings, booleans, enum variants. */
export function str(value: ValueSummary, name: string): string {
  const v = field(value, name);
  if (typeof v === 'string') return v;
  if (typeof v === 'boolean') return v ? 'yes' : 'no';
  if (typeof v === 'number') return String(v);
  if (typeof v === 'object' && v !== null && 'kind' in v && v.kind === 'enum') return v.variant;
  return '';
}

/** A boolean field, or `null` when absent. */
export function flag(value: ValueSummary, name: string): boolean | null {
  const v = field(value, name);
  return typeof v === 'boolean' ? v : null;
}

/** A point structure (`x`, `y`) of a field, as "x, y". */
export function point(value: ValueSummary, name: string): string {
  const v = field(value, name);
  if (v === undefined) return '';
  const x = num(v, 'x');
  const y = num(v, 'y');
  return x === null || y === null ? '' : `${round(x)}, ${round(y)}`;
}

/** A rectangle field (`std.rectangle`: centre, width, height), as "w × h". */
export function size(value: ValueSummary, name: string): string {
  const v = field(value, name);
  if (v === undefined) return '';
  const w = num(v, 'width');
  const h = num(v, 'height');
  return w === null || h === null ? '' : `${round(w)} × ${round(h)}`;
}

export function round(v: number): string {
  return String(Number(v.toPrecision(5)));
}

/** A score shown with its kind: a softmax value is not a calibrated probability. */
export function score(value: ValueSummary): string {
  const s = num(value, 'score');
  return s === null ? '' : s.toFixed(3);
}
