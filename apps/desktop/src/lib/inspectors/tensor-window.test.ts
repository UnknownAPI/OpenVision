import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen } from '@testing-library/svelte';
import type { TensorSummary } from '$lib/bindings/TensorSummary';
import type { TensorWindow } from '$lib/bindings/TensorWindow';
import TensorWindowView from './TensorWindowView.svelte';

const summary: TensorSummary = {
  type: 'core.tensor',
  element: 'f32',
  shape: [1, 3, 2, 2],
  bytes: 48,
  axes: ['batch', 'channel', 'height', 'width'],
  preview: [],
};

/** Channel c holds 10c, 10c + 1, 10c + 2, 10c + 3 (worked out for the test). */
function windowOf(index: number[], offset: number, limit: number): TensorWindow {
  const c = index[1] ?? 0;
  const all = [0, 1, 2, 3].map((i) => 10 * c + i);
  const values = all.slice(offset, offset + limit);
  return {
    summary,
    index,
    shape: [2, 2],
    statistics: { count: 4, min: all[0]!, max: all[3]!, mean: 10 * c + 1.5, std_dev: Math.sqrt(1.25), nan: 0, infinite: 0 },
    offset,
    values,
    total: 4,
    truncated: values.length < 4,
    transferred_bytes: 0,
  };
}

describe('the tensor window', () => {
  it('fixes the leading axes, shows statistics and values in rows of the last axis', async () => {
    const fetch = vi.fn((index: number[], offset: number, limit: number) => Promise.resolve(windowOf(index, offset, limit)));
    render(TensorWindowView, { summary, fetch, run: 1 });
    // Batch and channel are fixed by index; height and width are shown.
    expect(screen.getByTestId('tensor-index-0')).toBeTruthy();
    expect(screen.getByTestId('tensor-index-1')).toBeTruthy();
    expect(screen.queryByTestId('tensor-index-2')).toBeNull();
    await vi.waitFor(() => expect(screen.getByTestId('tensor-stats').textContent).toContain('mean 1.5'));
    expect(fetch).toHaveBeenLastCalledWith([0, 0], 0, 64);
    const rows = screen.getByTestId('tensor-values').querySelectorAll('tr');
    expect(rows).toHaveLength(2);
    expect(rows[1]!.textContent).toContain('2');
    // Choosing channel 2 asks for that slice only.
    await fireEvent.change(screen.getByTestId('tensor-index-1'), { target: { value: '2' } });
    await vi.waitFor(() => expect(screen.getByTestId('tensor-stats').textContent).toContain('mean 21.5'));
    expect(fetch).toHaveBeenLastCalledWith([0, 2], 0, 64);
    expect(screen.getByTestId('tensor-range').textContent).toContain('of 4');
  });

  it('shows the backend error instead of values', async () => {
    const fetch = vi.fn(() => Promise.reject(new Error('output `y` of `n` is not a tensor of the last run')));
    render(TensorWindowView, { summary, fetch, run: 1 });
    await vi.waitFor(() => expect(screen.getByTestId('tensor-window-error').textContent).toContain('not a tensor'));
  });
});
