// The instance a click in the viewer chose (a blob, a detection, a component:
// any item of a list whose overlays were drawn), said in words: which value it
// belongs to, which item of how many, and its values as the backend
// summarised them. Nothing here knows a type: a struct's fields, an opaque
// value's named parts or the value itself.

import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { formatValue } from '$lib/format';
import type { TypeMap } from '$lib/types';

export interface Instance {
  /** The run value (`valueKey`). */
  key: string;
  item: number;
  /** How many items the list has. */
  of: number;
  /** Its values, at most `MOST_FACTS`. */
  facts: { name: string; text: string }[];
}

export const MOST_FACTS = 6;

/** Item `item` of the list `value` of run value `key`, or null when it is no such item or was not sent. */
export function instanceOf(key: string, value: ValueSummary | undefined, item: number, types?: TypeMap): Instance | null {
  if (typeof value !== 'object' || value === null || !('kind' in value) || value.kind !== 'list') return null;
  const one = value.items[item];
  if (one === undefined) return null;
  const parts = typeof one === 'object' && one !== null && 'fields' in one && Array.isArray(one.fields) ? one.fields : null;
  const facts = parts
    ? parts.slice(0, MOST_FACTS).map((field) => ({ name: field.name, text: formatValue(field.value, types) }))
    : [{ name: 'value', text: formatValue(one, types) }];
  return { key, item, of: value.len, facts };
}
