import { fireEvent, render, screen } from '@testing-library/svelte';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import Tips from './Tips.svelte';

beforeEach(() => {
  vi.useFakeTimers();
  document.body.insertAdjacentHTML('beforeend', '<div id="t"><button title="Run the workflow (F5)"><i>x</i></button><p>none</p></div>');
});
afterEach(() => {
  vi.useRealTimers();
  document.getElementById('t')?.remove();
});

it('says titles itself, after a moment, and gives them back', async () => {
  render(Tips);
  const button = document.querySelector('#t button')!;
  await fireEvent.pointerOver(button.querySelector('i')!, { pointerType: 'mouse' });
  expect(button.hasAttribute('title')).toBe(false);
  expect(screen.queryByTestId('tip')).toBeNull();
  await vi.advanceTimersByTimeAsync(1000);
  expect(screen.getByTestId('tip').textContent).toBe('Run the workflow (F5)');
  await fireEvent.pointerOver(document.querySelector('#t p')!, { pointerType: 'mouse' });
  expect(button.getAttribute('title')).toBe('Run the workflow (F5)');
  expect(screen.queryByTestId('tip')).toBeNull();
});

it('is gone when the thing is used', async () => {
  render(Tips);
  const button = document.querySelector('#t button')!;
  await fireEvent.pointerOver(button, { pointerType: 'mouse' });
  await vi.advanceTimersByTimeAsync(1000);
  await fireEvent.pointerDown(button);
  expect(screen.queryByTestId('tip')).toBeNull();
});

it('takes nothing from what keeps a data-title of its own (a node of the graph far away showed no name)', async () => {
  render(Tips);
  document.getElementById('t')!.insertAdjacentHTML('beforeend', '<div id="own" data-title="Threshold"><b>inside</b></div>');
  const own = document.getElementById('own')!;
  await fireEvent.pointerOver(own.querySelector('b')!, { pointerType: 'mouse' });
  await vi.advanceTimersByTimeAsync(1000);
  await fireEvent.pointerOver(document.querySelector('#t p')!, { pointerType: 'mouse' });
  expect(own.getAttribute('data-title')).toBe('Threshold');
  expect(own.hasAttribute('title')).toBe(false);
});
