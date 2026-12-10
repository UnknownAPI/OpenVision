import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { Plot } from '$lib/bindings/Plot';
import PlotView from '$lib/panels/PlotView.svelte';

const plot: Plot = {
  title: 'Caliper profile',
  x_axis: { label: 'distance', unit: 'px' },
  y_axis: { label: 'intensity' },
  y2_axis: { label: 'gradient', unit: '/px' },
  series: [
    { id: 'projected', label: 'projected', kind: 'line', side: 'left', x: [0, 1, 2, 3], y: [10, 10, 200, 200] },
    { id: 'center', label: 'centre line', kind: 'line', side: 'left', x: [0, 1, 2, 3], y: [0, 0, 255, 255], hidden: true },
    { id: 'gradient', label: 'gradient', kind: 'line', side: 'right', x: [0, 1, 2, 3], y: [null, 0, 95, 0], decimated_from: 9000 },
  ],
  markers: [
    { x: 1.5, side: 'right', y: 95, label: 'edge 1', state: 'accepted' },
    { x: 0.5, side: 'right', label: 'edge 2', state: 'rejected', detail: 'wrong transition' },
  ],
  levels: [{ value: 10, side: 'right', label: 'min contrast' }],
  along: { frame: 'image', from: [0, 0], to: [3, 0], x_from: 0, x_to: 3, half_width: 1 },
};

describe('the plot view', () => {
  it('shows the plot with its axes, legend, levels and markers told apart by words', () => {
    render(PlotView, { plot });
    expect(screen.getByTestId('plot-title').textContent).toContain('Caliper profile');
    expect(screen.getByTestId('plot-x-axis').textContent).toBe('distance (px)');
    expect(screen.queryAllByTestId('plot-series-projected')).toHaveLength(1);
    expect(screen.queryAllByTestId('plot-series-center')).toHaveLength(0);
    expect(screen.getByTestId('plot-level-0')).toBeTruthy();
    const accepted = screen.getByTestId('plot-marker-row-0');
    const rejected = screen.getByTestId('plot-marker-row-1');
    expect(accepted.dataset.state).toBe('accepted');
    expect(accepted.textContent).toContain('accepted');
    expect(rejected.textContent).toContain('rejected');
    expect(rejected.textContent).toContain('wrong transition');
    expect(screen.getByTestId('plot-decimated').textContent).toContain('9000 points');
  });

  it('shows and hides series from the legend', async () => {
    render(PlotView, { plot });
    await fireEvent.click(screen.getByTestId('plot-legend-center'));
    expect(screen.queryAllByTestId('plot-series-center')).toHaveLength(1);
    await fireEvent.click(screen.getByTestId('plot-legend-projected'));
    expect(screen.queryAllByTestId('plot-series-projected')).toHaveLength(0);
  });

  it('reports the selected marker so the image can highlight it', async () => {
    const onfocus = vi.fn();
    render(PlotView, { plot, onfocus });
    await fireEvent.click(screen.getByTestId('plot-marker-row-1'));
    expect(onfocus).toHaveBeenLastCalledWith(0.5, plot.markers![1]);
    expect(screen.getByTestId('plot-marker-row-1').getAttribute('aria-pressed')).toBe('true');
    await fireEvent.click(screen.getByTestId('plot-marker-row-1'));
    expect(onfocus).toHaveBeenLastCalledWith(null, null);
  });
});
