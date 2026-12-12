// The inspectors of physical measurements on what a real run gave
// (`fixtures/physical-results.json`).
import { render, screen } from '@testing-library/svelte';
import { beforeAll, describe, expect, it } from 'vitest';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import ValueView from '$lib/inspectors/ValueView.svelte';
import results from '../../../test/fixtures/physical-results.json';
import { registerPhysicalInspectors } from './register';
import { rounded } from './results';

const value = (name: keyof typeof results) => structuredClone(results[name]) as unknown as ValueSummary;
const text = (id: string) => screen.getByTestId(id).textContent ?? '';
beforeAll(() => registerPhysicalInspectors());

describe('physical measurement inspectors', () => {
  it('shows value, uncertainty, where it comes from and what is missing', () => {
    render(ValueView, { value: value('distance'), types: new Map() });
    expect(text('physical-value')).toBe('35.709 ± 0.059 mm');
    expect(text('physical-measurement')).toContain('hole pitch');
    expect(text('physical-budget')).toContain('localisation of the features');
    expect(text('physical-budget')).toContain('assumed');
    expect(text('physical-missing')).toContain('dimensions of the calibration target');
    expect(text('physical-measurement')).toContain('plane@1');
  });

  it('says why there is no value, and shows none', () => {
    render(ValueView, { value: value('outside'), types: new Map() });
    expect(screen.queryByTestId('physical-value')).toBeNull();
    expect(text('physical-reason')).toContain('outside-calibration');
  });

  it('shows a decision the uncertainty leaves open as such', () => {
    render(ValueView, { value: value('judge'), types: new Map() });
    expect(text('physical-outcome')).toBe('indeterminate');
    expect(text('physical-decision-reason')).toContain('within-guard-band');
    expect(text('physical-decision')).toContain('35.72');
  });

  it('lists several in a table', () => {
    const list = { kind: 'list', type: { type: 'core.list', args: ['calib.length_result'] }, len: 2, items: [value('distance'), value('outside')] } as unknown as ValueSummary;
    render(ValueView, { value: list, types: new Map() });
    expect(text('physical-row-0')).toContain('35.709 ± 0.059 mm');
    expect(text('physical-row-1')).toContain('outside-calibration');
  });

  it('rounds to what the uncertainty carries', () => {
    expect(rounded(12.3456, 0.012)).toBe('12.346');
    expect(rounded(1234.56, 12)).toBe('1235');
    expect(rounded(0.123456789, null)).toBe('0.123457');
  });
});
