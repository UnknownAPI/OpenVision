// What the selected samples have in common, from the rows that are here. Rows
// that were not loaded are never guessed about: then it is not said.
import type { FieldValue } from '$lib/bindings/data/FieldValue';
import type { Row } from '$lib/bindings/data/Row';
import type { DataModel } from '$lib/state/data.svelte';
import { field } from './show';

export interface Chosen {
  rows: Row[];
  /** Every selected sample is among the rows. */
  complete: boolean;
}

export function chosenRows(data: DataModel): Chosen {
  const rows = [...data.pages.values()].flat().filter((row) => data.allSelected || data.selected.has(row.id));
  return { rows, complete: rows.length === data.selectedCount };
}

export type Common<T> = { kind: 'same'; value: T | undefined } | { kind: 'mixed' } | { kind: 'unseen' };

/** One value for all, several, or not known because not all rows are here. */
export function common<T>({ rows, complete }: Chosen, of: (row: Row) => T | undefined): Common<T> {
  const seen = new Set(rows.map((row) => JSON.stringify(of(row)) ?? ''));
  if (seen.size > 1) return { kind: 'mixed' };
  return complete ? { kind: 'same', value: rows[0] && of(rows[0]) } : { kind: 'unseen' };
}

export interface Held {
  id: string;
  /** How many of the rows that are here have it. */
  count: number;
}

/** What is held by some of them, the most frequent first. */
export function held({ rows }: Chosen, of: (row: Row) => string[]): Held[] {
  const counts = new Map<string, number>();
  for (const row of rows) for (const id of new Set(of(row))) counts.set(id, (counts.get(id) ?? 0) + 1);
  return [...counts].map(([id, count]) => ({ id, count })).sort((a, b) => b.count - a.count || a.id.localeCompare(b.id));
}

/** What stands in an empty field. */
export function hint(value: Common<FieldValue>, unit?: string): string {
  if (value.kind === 'mixed') return 'various';
  if (value.kind === 'unseen') return 'not all are loaded';
  if (value.value === undefined) return unit ? `missing (${unit})` : 'missing';
  return typeof value.value === 'object' ? field(value.value) : '';
}
