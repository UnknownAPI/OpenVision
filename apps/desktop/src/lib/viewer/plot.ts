// Generic diagnostic plots (ADR 0043): everything the chart computes from a
// `Plot` the backend sends, kept apart from drawing so it can be tested.
// Nothing here knows which node or type a plot came from.

import type { MarkerState } from '$lib/bindings/MarkerState';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Plot } from '$lib/bindings/Plot';
import type { PlotMarker } from '$lib/bindings/PlotMarker';
import type { PlotSeries } from '$lib/bindings/PlotSeries';
import type { PlotSide } from '$lib/bindings/PlotSide';

export interface Range {
  min: number;
  max: number;
}

/** The series shown at first: those the plot does not hide. */
export function initiallyVisible(plot: Plot): Set<string> {
  return new Set(plot.series.filter((s) => !s.hidden).map((s) => s.id));
}

function padded(min: number, max: number): Range {
  if (!Number.isFinite(min) || !Number.isFinite(max)) return { min: 0, max: 1 };
  // One value: a range of its own order, so that it can be read.
  if (min === max) {
    const around = Math.abs(min) * 0.5 || 1;
    return { min: min - around, max: max + around };
  }
  const pad = (max - min) * 0.05;
  return { min: min - pad, max: max + pad };
}

/** How wide a bar of a series is: most of the smallest step between two. */
export function barWidth(series: PlotSeries): number {
  const x = [...series.x].sort((a, b) => a - b);
  const steps = x.slice(1).map((v, i) => v - x[i]!).filter((d) => d > 0);
  return 0.8 * (steps.length > 0 ? Math.min(...steps) : 1);
}

/** The extent of the x axis over every series and marker. */
export function xExtent(plot: Plot): Range {
  let min = Infinity;
  let max = -Infinity;
  for (const s of plot.series) {
    const half = s.kind === 'bars' ? barWidth(s) / 2 : 0;
    for (const x of s.x) {
      min = Math.min(min, x - half);
      max = Math.max(max, x + half);
    }
  }
  for (const m of plot.markers ?? []) {
    min = Math.min(min, m.x);
    max = Math.max(max, m.x);
  }
  if (!Number.isFinite(min)) return { min: 0, max: 1 };
  return min === max ? { min: min - 1, max: max + 1 } : { min, max };
}

/** The range of one vertical axis over its visible series, levels and markers within `x`. */
export function yExtent(plot: Plot, side: PlotSide, visible: Set<string>, x: Range): Range {
  let min = Infinity;
  let max = -Infinity;
  for (const s of plot.series) {
    if ((s.side ?? 'left') !== side || !visible.has(s.id)) continue;
    s.x.forEach((xv, i) => {
      const y = s.y[i];
      if (y === null || y === undefined || xv < x.min || xv > x.max) return;
      // A bar stands on zero.
      min = Math.min(min, y, s.kind === 'bars' ? 0 : y);
      max = Math.max(max, y, s.kind === 'bars' ? 0 : y);
    });
  }
  for (const l of plot.levels ?? []) {
    if ((l.side ?? 'left') !== side) continue;
    min = Math.min(min, l.value);
    max = Math.max(max, l.value);
  }
  for (const m of plot.markers ?? []) {
    if ((m.side ?? 'left') !== side || m.y === undefined || m.y === null) continue;
    min = Math.min(min, m.y);
    max = Math.max(max, m.y);
  }
  return padded(min, max);
}

/** Whether a vertical axis has anything to show. */
export function usesSide(plot: Plot, side: PlotSide, visible: Set<string>): boolean {
  return (
    plot.series.some((s) => (s.side ?? 'left') === side && visible.has(s.id)) ||
    (plot.levels ?? []).some((l) => (l.side ?? 'left') === side)
  );
}

/** About `count` round tick values covering `range`. */
export function ticks(range: Range, count = 5): number[] {
  const span = range.max - range.min;
  if (!(span > 0)) return [range.min];
  const raw = span / count;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= raw) ?? raw;
  const first = Math.ceil(range.min / step) * step;
  const out: number[] = [];
  for (let v = first; v <= range.max + step * 1e-9; v += step) out.push(Math.abs(v) < step * 1e-9 ? 0 : v);
  return out;
}

/** Index of the sample of `series` nearest to `x` (the x values of a line and of bars ascend). */
export function nearestIndex(series: PlotSeries, x: number): number | null {
  const xs = series.x;
  if (xs.length === 0) return null;
  // Points stand in any order.
  if (series.kind === 'points') return xs.reduce((best, v, i) => (Math.abs(v - x) < Math.abs(xs[best]! - x) ? i : best), 0);
  let lo = 0;
  let hi = xs.length - 1;
  while (hi - lo > 1) {
    const mid = (lo + hi) >> 1;
    if ((xs[mid] ?? Infinity) <= x) lo = mid;
    else hi = mid;
  }
  return Math.abs((xs[lo] ?? Infinity) - x) <= Math.abs((xs[hi] ?? Infinity) - x) ? lo : hi;
}

export interface Reading {
  id: string;
  label: string;
  x: number;
  y: number | null;
  unit: string | null;
}

/** The value of every visible series at the sample nearest to `x`. */
export function readout(plot: Plot, x: number, visible: Set<string>): Reading[] {
  return plot.series
    .filter((s) => visible.has(s.id))
    .flatMap((s) => {
      const i = nearestIndex(s, x);
      if (i === null) return [];
      const axis = (s.side ?? 'left') === 'right' ? plot.y2_axis : plot.y_axis;
      return [{ id: s.id, label: s.label, x: s.x[i] ?? x, y: s.y[i] ?? null, unit: axis?.unit ?? null }];
    });
}

/** The number of one series at one place. */
export interface PlotPoint {
  series: string;
  index: number;
}

/**
 * What is under a place of the window: the nearest dot within `reach` pixels,
 * or the bar it is over. A line has no points of its own to choose.
 */
export function pointUnder(plot: Plot, visible: Set<string>, at: { x: number; y: number }, place: (x: number, y: number, side: PlotSide) => { x: number; y: number }, reach = 10): PlotPoint | null {
  let best: PlotPoint | null = null;
  let least = reach;
  for (const s of plot.series) {
    if (!visible.has(s.id) || s.kind === 'line') continue;
    s.x.forEach((x, index) => {
      const y = s.y[index];
      if (y === null || y === undefined) return;
      const p = place(x, y, s.side ?? 'left');
      if (s.kind === 'bars') {
        const zero = place(x, 0, s.side ?? 'left');
        const half = Math.abs(place(x + barWidth(s) / 2, 0, s.side ?? 'left').x - zero.x);
        if (Math.abs(at.x - p.x) <= half && at.y >= Math.min(p.y, zero.y) - 3 && at.y <= Math.max(p.y, zero.y) + 3 && least === reach) best = { series: s.id, index };
        return;
      }
      const far = Math.hypot(p.x - at.x, p.y - at.y);
      if (far < least) [best, least] = [{ series: s.id, index }, far];
    });
  }
  return best;
}

/** Every number of a plot as a table to paste; what is not defined stays empty. */
export function asTable(plot: Plot): string {
  const named = (axis: { label: string; unit?: string | null } | undefined) => (axis ? `${axis.label}${axis.unit ? ` [${axis.unit}]` : ''}` : '');
  const rows = plot.series.flatMap((s) => s.x.map((x, i) => [s.label, x, s.y[i] ?? ''].join('\t')));
  const right = plot.series.some((s) => s.side === 'right') ? ` / ${named(plot.y2_axis)}` : '';
  return [['series', named(plot.x_axis), named(plot.y_axis) + right].join('\t'), ...rows].join('\n');
}

/** How a marker is told apart without colour: a glyph and a word. */
export function markerGlyph(state: MarkerState): { glyph: string; word: string } {
  switch (state) {
    case 'accepted':
      return { glyph: '▲', word: 'accepted' };
    case 'rejected':
      return { glyph: '✕', word: 'rejected' };
    case 'expected':
      return { glyph: '◇', word: 'expected' };
    default:
      return { glyph: '○', word: 'candidate' };
  }
}

/** The image position of `x` on a plot placed along an image (`null` when it is not). */
export function imagePoint(plot: Plot, x: number): [number, number] | null {
  const a = plot.along;
  if (!a) return null;
  const span = a.x_to - a.x_from;
  const t = span === 0 ? 0 : (x - a.x_from) / span;
  return [a.from[0] + t * (a.to[0] - a.from[0]), a.from[1] + t * (a.to[1] - a.from[1])];
}

/**
 * What the image viewer highlights for a position on the plot: a line
 * across the placed band at `x`, and for a marker a circle at its position
 * and its label. `null` for a plot not placed in an image.
 */
export function focusOverlay(plot: Plot, x: number, marker: PlotMarker | null): Overlay | null {
  const a = plot.along;
  const p = imagePoint(plot, x);
  if (!a || !p) return null;
  const dx = a.to[0] - a.from[0];
  const dy = a.to[1] - a.from[1];
  const length = Math.hypot(dx, dy) || 1;
  const half = Math.max(a.half_width, length * 0.02, 1);
  const [nx, ny] = [-dy / length, dx / length];
  const overlay: Overlay = {
    frame: a.frame,
    shapes: [
      { kind: 'polyline', points: [a.from, a.to], closed: false },
      {
        kind: 'polyline',
        points: [
          [p[0] - nx * half, p[1] - ny * half],
          [p[0] + nx * half, p[1] + ny * half],
        ],
        closed: false,
      },
    ],
  };
  if (marker) {
    const { glyph, word } = markerGlyph(marker.state);
    overlay.shapes.push({ kind: 'circle', x: p[0], y: p[1], radius: Math.max(1.5, half * 0.4) });
    overlay.shapes.push({ kind: 'label', x: p[0] + nx * half, y: p[1] + ny * half, text: `${glyph} ${marker.label} (${word})` });
  }
  return overlay;
}
