import { fireEvent, render, screen } from '@testing-library/svelte';
import { describe, expect, it, vi } from 'vitest';
import ScalarEditor from './ScalarEditor.svelte';

describe('ScalarEditor', () => {
  it('refuses a number outside the declared range and says which values are accepted', async () => {
    const onchange = vi.fn();
    render(ScalarEditor, { value: 1, type: 'core.int', onchange, label: 'Reach', range: { min: 1, max: 8 } });
    const field = screen.getByLabelText('Reach') as HTMLInputElement;
    expect(field.getAttribute('title')).toBe('A number between 1 and 8');
    await fireEvent.input(field, { target: { value: '9' } });
    await fireEvent.blur(field);
    expect(field.getAttribute('aria-invalid')).toBe('true');
    expect(onchange).not.toHaveBeenCalled();
    await fireEvent.input(field, { target: { value: '8' } });
    await fireEvent.blur(field);
    expect(onchange).toHaveBeenCalledWith(8);
  });
});
