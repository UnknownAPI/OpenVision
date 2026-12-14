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
    { x: 11.2568, side: 'right', y: 95, label: 'edge 1', state: 'accepted' },
    { x: 0.5, side: 'right', label: 'edge 2', state: 'rejected', detail: 'wrong transition' },
  ],
  levels: [{ value: 10, side: 'right', label: 'min contrast' }],
  along: { frame: 'image', from: [0, 0], to: [3, 0], x_from: 0, x_to: 3, half_width: 1 },
};

describe('the plot view', () => {
  it('draws points as dots and bars on zero, a single one too', () => {
    const axes = { x_axis: { label: 'view' }, y_axis: { label: 'error', unit: 'px' } };
    const { unmount } = render(PlotView, {
      plot: { title: 'p', ...axes, series: [{ id: 'fit', label: 'fit', kind: 'points', side: 'left', x: [1, 2, 3], y: [0.1, null, 0.2] }] },
    });
    expect(screen.getByTestId('plot-series-fit').querySelectorAll('circle')).toHaveLength(2);
    unmount();
    render(PlotView, { plot: { title: 'b', ...axes, series: [{ id: 'rms', label: 'rms', kind: 'bars', side: 'left', x: [0], y: [0.012] }] } });
    const bar = screen.getByTestId('plot-series-rms').querySelector('rect')!;
    expect(Number(bar.getAttribute('height'))).toBeGreaterThan(20);
    expect(Number(bar.getAttribute('width'))).toBeGreaterThan(20);
  });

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
    // Where an edge lies is read here: two places behind the point.
    expect(accepted.textContent).toContain(' at 11.26 px');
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
