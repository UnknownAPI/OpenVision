// How answers of the training service are put into words and charts.

import type { ResultFilter } from '$lib/bindings/data/ResultFilter';
import type { ComparedExperiment } from '$lib/bindings/training/ComparedExperiment';
import type { Plot } from '$lib/bindings/Plot';
import { number, titled, words } from '$lib/data/show';

type Curves = { [key in string]?: [number, number][] };

export function duration(seconds: number): string {
  if (seconds < 60) return `${number(seconds, 2)} s`;
  const minutes = Math.round(seconds / 60);
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}
export function size(bytes: number): string {
  return bytes < 1e6 ? `${number(bytes / 1e3, 3)} kB` : `${number(bytes / 1e6, 3)} MB`;
}

/** `0.1, 0.01` or `sgd, adam`: numbers stay numbers. */
export function sweepValues(text: string): (string | number | boolean)[] {
  const value = (t: string) => (t === 'true' ? true : t === 'false' ? false : Number.isFinite(Number(t)) ? Number(t) : t);
  return text.split(',').map((t) => t.trim()).filter((t) => t !== '').map(value);
}

const last = (id: string) => id.slice(id.indexOf('.') + 1);
const line = (id: string, label: string, points: [number, number][]) => ({
  id,
  label,
  kind: 'line' as const,
  side: 'left' as const,
  x: points.map((p) => p[0]),
  y: points.map((p) => p[1]),
});
function plot(title: string, series: Plot['series']): Plot {
  return { title: titled(title), x_axis: { label: 'Epoch' }, y_axis: { label: titled(title) }, series };
}

/** One chart per number; what is measured on both parts shares one. */
export function curvePlots(curves: Curves): Plot[] {
  const by = new Map<string, Plot['series']>();
  for (const [id, points] of Object.entries(curves)) {
    if (!points || points.length === 0) continue;
    const part = id.slice(0, Math.max(0, id.indexOf('.')));
    by.set(last(id), [...(by.get(last(id)) ?? []), line(id, titled(part || id), points)]);
  }
  return [...by.entries()].sort(([a], [b]) => Number(b === 'loss') - Number(a === 'loss')).map(([title, series]) => plot(title, series));
}

/** The same number of several experiments in one chart. */
export function sideBySide(all: ComparedExperiment[]): Plot[] {
  const ids = [...new Set(all.flatMap((e) => Object.keys(e.curves)))].sort();
  return ids.map((id) => plot(id, all.flatMap((e) => (e.curves[id]?.length ? [line(`${e.id}-${id}`, e.id, e.curves[id])] : []))));
}

/** The results that show what a model has still to learn. */
export const WRONG: [ResultFilter['is'], string][] = [
  ['missed', 'missed something'],
  ['false_finding', 'false detection'],
  ['wrong_label', 'wrong class'],
  ['false_acceptance', 'accepted a bad part'],
  ['false_rejection', 'rejected a good part'],
  ['wrong_text', 'read something else'],
  ['undecided', 'did not decide'],
];
export const WRONG_USUALLY: ResultFilter['is'][] = ['missed', 'false_finding', 'wrong_label'];
