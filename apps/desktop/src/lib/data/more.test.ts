// A menu behind one button, from the keyboard alone.
import { createRawSnippet } from 'svelte';
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { expect, it, vi } from 'vitest';
import More from './More.svelte';

const used = vi.fn();
const children = createRawSnippet(() => ({
  render: () => '<div><button>First</button><button disabled>Never</button><button>Last</button></div>',
  setup: (element) => {
    for (const button of element.querySelectorAll('button')) button.addEventListener('click', () => used(button.textContent));
  },
}));
const focused = () => document.activeElement?.textContent;

async function opened(): Promise<HTMLElement> {
  render(More, { testid: 'more', children });
  const button = screen.getByTestId('more');
  button.focus();
  await fireEvent.click(button);
  await waitFor(() => expect(focused()).toBe('First'));
  return button;
}

it('takes the focus, goes from entry to entry with the arrows, and passes over what cannot be used', async () => {
  await opened();
  await fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
  expect(focused()).toBe('Last');
  await fireEvent.keyDown(document.activeElement!, { key: 'ArrowDown' });
  expect(focused()).toBe('First');
  await fireEvent.keyDown(document.activeElement!, { key: 'ArrowUp' });
  expect(focused()).toBe('Last');
});

it('closes with Escape and gives the focus back, with nothing used', async () => {
  const button = await opened();
  await fireEvent.keyDown(document.activeElement!, { key: 'Escape' });
  await waitFor(() => expect(button.getAttribute('aria-expanded')).toBe('false'));
  await waitFor(() => expect(document.activeElement).toBe(button));
  expect(used).not.toHaveBeenCalled();
});

it('gives the focus back when an entry was used', async () => {
  const button = await opened();
  await fireEvent.click(screen.getByText('Last'));
  expect(used).toHaveBeenCalledWith('Last');
  await waitFor(() => expect(document.activeElement).toBe(button));
});

it('closes with Escape while the focus is still on the button', async () => {
  const button = await opened();
  button.focus();
  await fireEvent.keyDown(button, { key: 'Escape' });
  await waitFor(() => expect(button.getAttribute('aria-expanded')).toBe('false'));
});
