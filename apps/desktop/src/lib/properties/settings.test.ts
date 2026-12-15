// The settings of the studios (P116): one row as a property of a node is
// shown, with where its value comes from: set here (the blue point leads back
// to the default), the default (said so), or nothing.
import { describe, expect, it, vi } from 'vitest';
import { fireEvent, render, screen, within } from '@testing-library/svelte';
import type { Method } from '$lib/bindings/Method';
import type { MetadataField } from '$lib/bindings/data/MetadataField';
import Parameters from '$lib/data/Parameters.svelte';
import MethodForm from '$lib/studio/MethodForm.svelte';

const row = (name: string) => screen.getByRole('group', { name });

describe('settings of a studio', () => {
  it('tells a value set from the default and from nothing, and goes back to the default', async () => {
    const fields: MetadataField[] = [
      { id: 'threshold', name: 'Threshold', kind: 'number', minimum: 0, maximum: 255 },
      { id: 'mode', name: 'Mode', kind: 'choice', allowed: ['fast', 'exact'] },
      { id: 'note', name: 'Note', kind: 'text' },
    ];
    const onchange = vi.fn();
    render(Parameters, { fields, values: { threshold: 90 }, usual: { threshold: 128, mode: 'fast' }, onchange });
    expect(row('Threshold').dataset.source).toBe('set');
    expect(row('Mode').dataset.source).toBe('default');
    expect(within(row('Mode')).getByText('default')).toBeTruthy();
    expect(row('Note').dataset.source).toBe('unset');
    expect(row('Threshold').title).toContain('Default: 128');
    expect(row('Threshold').title).toContain('Range: 0 to 255');
    await fireEvent.click(screen.getByLabelText('Reset Threshold'));
    expect(onchange).toHaveBeenCalledWith('threshold', null);
    expect(screen.queryByLabelText('Reset Mode')).toBeNull();
  });

  it('shows a method setting of the calibration studio the same way', async () => {
    const method = {
      kind: 'detector',
      node: 'calib.detect',
      name: 'Detect',
      description: 'Finds the target.',
      inputs: [
        { definition: { id: 'tolerance', display_name: 'Tolerance', description: 'How far a corner may be.', type: 'core.float', default: 2 }, file: null },
        { definition: { id: 'refine', display_name: 'Refine', description: '', type: 'core.bool', default: true }, file: null },
      ],
    } as unknown as Method;
    const onchange = vi.fn();
    render(MethodForm, { methods: [method], choice: { node: 'calib.detect', inputs: { tolerance: 3 }, files: {} }, types: new Map(), onchange, pickFile: async () => null, testid: 'detector' });
    expect(screen.getByTestId('detector-tolerance').dataset.source).toBe('set');
    expect(screen.getByTestId('detector-refine').dataset.source).toBe('default');
    await fireEvent.click(screen.getByLabelText('Reset Tolerance'));
    expect(onchange).toHaveBeenCalledWith({ node: 'calib.detect', inputs: {}, files: {} });
  });
});
