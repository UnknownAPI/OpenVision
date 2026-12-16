// A question in a sheet keeps Escape and Tab when the focus fell to the page,
// as it does when a button is disabled while it works (the pretrained models).
import { fireEvent, render } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { describe, expect, it, vi } from 'vitest';
import AskSheet from './AskSheet.svelte';

const children = createRawSnippet(() => ({ render: () => '<button data-testid="inside">Download</button>' }));

describe('a question in a sheet', () => {
  it('is left with Escape when the focus fell to the page', async () => {
    const leave = vi.fn();
    render(AskSheet, { label: 'Question', testid: 'question', leave, children });
    (document.activeElement as HTMLElement | null)?.blur();
    expect(document.activeElement).toBe(document.body);
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(leave).toHaveBeenCalledOnce();
  });

  it('takes Tab back into itself from the page', async () => {
    const { getByTestId } = render(AskSheet, { label: 'Question', testid: 'question', leave: () => {}, children });
    (document.activeElement as HTMLElement | null)?.blur();
    await fireEvent.keyDown(window, { key: 'Tab' });
    expect(getByTestId('question').contains(document.activeElement)).toBe(true);
  });
});
