import { describe, expect, it } from 'vitest';
import type { Plot } from '$lib/bindings/Plot';
import { focusOverlay, imagePoint, initiallyVisible, markerGlyph, nearestIndex, readout, ticks, usesSide, xExtent, yExtent } from './plot';

const plot: Plot = {
  title: 'Caliper profile',
  x_axis: { label: 'distance', unit: 'px' },
  y_axis: { label: 'intensity' },
  y2_axis: { label: 'gradient', unit: '/px' },
  series: [
    { id: 'projected', label: 'projected', kind: 'line', side: 'left', x: [0, 1, 2, 3, 4], y: [10, 10, null, 200, 200] },
    { id: 'center', label: 'centre line', kind: 'line', side: 'left', x: [0, 1, 2, 3, 4], y: [0, 0, 0, 255, 255], hidden: true },
    { id: 'gradient', label: 'gradient', kind: 'line', side: 'right', x: [0, 1, 2, 3, 4], y: [null, 0, 95, 95, 0] },
  ],
  markers: [
    { x: 2.5, side: 'right', y: 95, label: 'edge 1', state: 'accepted' },
    { x: 1, side: 'right', label: 'edge 2', state: 'rejected', detail: 'wrong transition' },
  ],
  levels: [{ value: 10, side: 'right', label: 'min contrast' }],
  along: { frame: 'image', from: [10, 5], to: [14, 5], x_from: 0, x_to: 4, half_width: 2 },
};

describe('diagnostic plots', () => {
  it('starts with the series the plot does not hide', () => {
    expect([...initiallyVisible(plot)]).toEqual(['projected', 'gradient']);
  });

  it('scales each axis to what is visible on it, levels and markers included', () => {
    const visible = initiallyVisible(plot);
    expect(xExtent(plot)).toEqual({ min: 0, max: 4 });
    const left = yExtent(plot, 'left', visible, { min: 0, max: 4 });
    expect(left.min).toBeLessThan(10);
    expect(left.max).toBeGreaterThan(200);
    expect(left.max).toBeLessThan(255);
    // Zoomed to the start: only the low part of the profile.
    const zoomed = yExtent(plot, 'left', visible, { min: 0, max: 1 });
    expect(zoomed.max).toBeLessThan(200);
    expect(usesSide(plot, 'right', visible)).toBe(true);
    expect(usesSide(plot, 'right', new Set(['projected']))).toBe(true); // the level is on it
  });

  it('reads every visible series at the nearest sample, gaps as null', () => {
    const r = readout(plot, 2.2, initiallyVisible(plot));
    expect(r).toEqual([
      { id: 'projected', label: 'projected', x: 2, y: null, unit: null },
      { id: 'gradient', label: 'gradient', x: 2, y: 95, unit: '/px' },
    ]);
    expect(nearestIndex(plot.series[0]!, 3.6)).toBe(4);
    expect(nearestIndex(plot.series[0]!, -5)).toBe(0);
  });

  it('gives round ticks', () => {
    expect(ticks({ min: 0, max: 10 })).toEqual([0, 2, 4, 6, 8, 10]);
    expect(ticks({ min: -0.3, max: 0.3 }, 3)).toEqual([-0.2, 0, 0.2]);
  });

  it('tells markers apart without colour', () => {
    const words = (['accepted', 'rejected', 'expected', 'candidate'] as const).map((s) => markerGlyph(s));
    expect(new Set(words.map((w) => w.glyph)).size).toBe(4);
    expect(words.map((w) => w.word)).toEqual(['accepted', 'rejected', 'expected', 'candidate']);
  });

  it('places a position of the plot in the image and highlights it there', () => {
    expect(imagePoint(plot, 2.5)).toEqual([12.5, 5]);
    const focus = focusOverlay(plot, 2.5, plot.markers![0]!)!;
    expect(focus.frame).toBe('image');
    // The caliper's axis, a line across the band at the position, a circle and a label.
    expect(focus.shapes.map((s) => s.kind)).toEqual(['polyline', 'polyline', 'circle', 'label']);
    expect(focus.shapes[1]).toEqual({ kind: 'polyline', points: [[12.5, 3], [12.5, 7]], closed: false });
    expect(focus.shapes[3]).toMatchObject({ text: '▲ edge 1 (accepted)' });
    expect(focusOverlay({ ...plot, along: undefined }, 1, null)).toBeNull();
  });
});
