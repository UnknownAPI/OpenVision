import { fireEvent, render, screen } from '@testing-library/svelte';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import Controls from '../../../test/Controls.svelte';
import { hexOf, hexOfHsv, hsvOf } from './color/convert';
import { placeAt } from './popup/place';

const told = vi.fn();
beforeEach(() => told.mockClear());
const said = (what: string) => told.mock.calls.filter(([w]) => w === what).map(([, v]) => v);

describe('a choice', () => {
  const select = () => screen.getByTestId('select') as HTMLSelectElement;

  it('opens its own list, never the one of the browser', async () => {
    render(Controls, { told });
    const down = new MouseEvent('mousedown', { bubbles: true, cancelable: true });
    select().dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
    const list = await screen.findByRole('listbox');
    expect([...list.querySelectorAll('[role=option]')].map((o) => o.getAttribute('aria-selected'))).toEqual(['false', 'true', 'false']);
    await fireEvent.click(screen.getByText('Aa', { selector: '.ov-list span' }));
    expect(said('select')).toEqual(['a']);
    expect(screen.getByTestId('chosen').textContent).toBe('a');
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(document.activeElement).toBe(select());
  });

  it('goes by keys, past what is not offered, and Escape changes nothing', async () => {
    render(Controls, { told, many: 5 });
    await fireEvent.keyDown(select(), { key: 'ArrowDown' });
    let list = await screen.findByRole('listbox');
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    expect(list.querySelector('[data-here]')?.textContent).toContain('Dd');
    await fireEvent.keyDown(list, { key: 'Escape' });
    expect(said('select')).toEqual([]);
    await fireEvent.keyDown(select(), { key: 'Enter' });
    list = await screen.findByRole('listbox');
    // Type-ahead.
    await fireEvent.keyDown(list, { key: 'e' });
    await fireEvent.keyDown(list, { key: 'Enter' });
    expect(said('select')).toEqual(['e']);
  });

  it('does not take what is not offered, and says why', async () => {
    render(Controls, { told });
    await fireEvent.mouseDown(select());
    const off = (await screen.findByText('Not offered here')).closest('[role=option]')!;
    expect(off.getAttribute('aria-disabled')).toBe('true');
    await fireEvent.click(off);
    expect(said('select')).toEqual([]);
  });

  it('is searched when it is long', async () => {
    render(Controls, { told, many: 14 });
    await fireEvent.mouseDown(select());
    const find = await screen.findByLabelText('Search');
    await fireEvent.input(find, { target: { value: 'kk' } });
    await fireEvent.keyDown(find, { key: 'Enter' });
    expect(said('select')).toEqual(['k']);
  });

  it('says what it is where there is one only', async () => {
    render(Controls, { told, many: 1 });
    expect(select().dataset.single).toBe('true');
    await fireEvent.mouseDown(select());
    expect(screen.queryByRole('listbox')).toBeNull();
  });
});

describe('a number', () => {
  const field = () => screen.getByRole('spinbutton', { name: 'Number' }) as HTMLInputElement;

  it('keeps every digit, and refuses what may not be instead of changing it', async () => {
    render(Controls, { told });
    expect(field().value).toBe('0.123456789012');
    await fireEvent.focus(field());
    await fireEvent.input(field(), { target: { value: '12' } });
    expect(field().getAttribute('aria-invalid')).toBe('true');
    await fireEvent.blur(field());
    expect(field().value).toBe('0.123456789012');
    await fireEvent.input(field(), { target: { value: '9.000000000001' } });
    await fireEvent.blur(field());
    expect(said('number')).toEqual([9.000000000001]);
  });

  it('is one change for several steps, and Escape takes them back', async () => {
    vi.useFakeTimers();
    render(Controls, { told, number: 2 });
    for (let i = 0; i < 3; i++) await fireEvent.keyDown(field(), { key: 'ArrowUp' });
    expect(said('live')).toHaveLength(3);
    expect(said('number')).toEqual([]);
    await fireEvent.keyDown(field(), { key: 'Escape' });
    expect(field().value).toBe('2');
    for (let i = 0; i < 2; i++) await fireEvent.keyDown(field(), { key: 'ArrowUp' });
    vi.runAllTimers();
    expect(said('number')).toHaveLength(1);
    vi.useRealTimers();
  });
});

describe('a colour', () => {
  const patch = () => screen.getByRole('button', { name: 'Colour' });

  it('shows at once, is one change, and Escape brings the old one back', async () => {
    render(Controls, { told });
    await fireEvent.click(patch());
    const area = screen.getByTestId('color-area');
    for (let i = 0; i < 4; i++) await fireEvent.keyDown(area, { key: 'ArrowLeft', shiftKey: true });
    expect(said('shown')).toHaveLength(4);
    expect(said('color')).toEqual([]);
    await fireEvent.keyDown(area, { key: 'Escape' });
    expect(said('shown').at(-1)).toBe('#e69f00');
    expect(said('color')).toEqual([]);
    await fireEvent.click(patch());
    await fireEvent.input(screen.getByTestId('color-hex'), { target: { value: 'rgb(18, 52, 86)' } });
    await fireEvent.pointerDown(document.body);
    expect(said('color')).toEqual(['#123456']);
  });

  it('takes one of the palette or of the others with one press', async () => {
    render(Controls, { told });
    await fireEvent.click(patch());
    await fireEvent.click(screen.getByRole('button', { name: 'scratch' }));
    expect(said('color')).toEqual(['#123456']);
    expect(screen.queryByTestId('color-picker')).toBeNull();
  });

  it('comes back exactly from hue, saturation and brightness', () => {
    for (let n = 0; n < 0xffffff; n += 4099) {
      const hex = `#${n.toString(16).padStart(6, '0')}`;
      expect(hexOfHsv(hsvOf(hex))).toBe(hex);
    }
    expect(hexOf('#AbC')).toBe('#aabbcc');
    expect(hexOf('12, 300, 4')).toBeNull();
  });
});

it('suggests, and takes anything else as well', async () => {
  render(Controls, { told });
  const field = screen.getByRole('combobox', { name: 'Metric' });
  await fireEvent.input(field, { target: { value: 'rec' } });
  await fireEvent.keyDown(field, { key: 'Enter' });
  expect(said('suggest')).toEqual(['recall']);
});

describe('where something opens', () => {
  const at = { left: 700, right: 760, top: 500, bottom: 520 };
  const how = { align: 'start', side: 'below', gap: 4 } as const;
  it('is inside the window, on the side with room', () => {
    expect(placeAt(at, { width: 200, height: 60 }, { width: 800, height: 600 }, how)).toMatchObject({ side: 'below', left: 592, top: 524 });
    expect(placeAt(at, { width: 200, height: 300 }, { width: 800, height: 600 }, how)).toMatchObject({ side: 'above', top: 196 });
    // Too high for both: the larger side, and it scrolls.
    expect(placeAt(at, { width: 200, height: 2000 }, { width: 800, height: 600 }, how)).toMatchObject({ side: 'above', top: 8, height: 488 });
  });
});
