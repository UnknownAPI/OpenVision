// The dimensional-inspection example in the editor. Its types — two
// structures, an enum and an opaque value — come from the example extension;
// nothing here names them except the assertions. The document and the run
// are fixtures produced by the real backend from the example files.

import { render, screen, within } from '@testing-library/svelte';
import { beforeAll, describe, expect, it } from 'vitest';
import { registerBuiltins } from '$lib/extensibility/builtins';
import { projectGraph } from '$lib/graph/projection';
import { AppModel } from '$lib/state/app.svelte';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import BottomPanel from './BottomPanel.svelte';
import WorkflowPanel from '../../test/WorkflowViews.svelte';

beforeAll(registerBuiltins);

async function ready() {
  const backend = new FakeBackend();
  backend.doc = fixtures.dimensionalDocument();
  backend.nextRun = fixtures.dimensionalRun();
  const model = new AppModel(backend);
  await model.init();
  return { model, backend };
}

describe('the dimensional-inspection example', () => {
  it('opens without problems', async () => {
    const { model } = await ready();
    expect(model.doc?.valid).toBe(true);
    expect(model.doc?.diagnostics).toEqual([]);
  });

  it('shows its variables with the types the extension registered', async () => {
    const { model } = await ready();
    render(WorkflowPanel, { model });

    const spec = screen.getByTestId('variable-spec');
    expect((within(spec).getByLabelText('Type of spec') as HTMLSelectElement).value).toBe('example.tolerance');
    expect((within(spec).getByLabelText('Scope of spec') as HTMLSelectElement).value).toBe('constant');

    const mode = screen.getByTestId('variable-mode');
    expect((within(mode).getByLabelText('Type of mode') as HTMLSelectElement).value).toBe('example.inspection_mode');

    const limits = screen.getByTestId('variable-limits');
    expect((within(limits).getByLabelText('Source of limits') as HTMLSelectElement).value).toBe('expression');
  });

  it('projects expression bindings and the generic nodes onto the canvas', async () => {
    const { model } = await ready();
    const graph = projectGraph(model.doc!, model.definitions, null, model.types);
    const ids = graph.nodes.map((node) => node.id).sort();
    expect(ids).toEqual(['count', 'high', 'largest', 'limits', 'low', 'pass', 'reason', 'report', 'smallest']);
    const text = JSON.stringify(graph.nodes.find((node) => node.id === 'pass'));
    expect(text).toContain('expression');
  });

  it('shows the published structure, opaque value and verdict after a run', async () => {
    const { model } = await ready();
    await model.runWorkflow();
    model.bottomTab = 'results';
    render(BottomPanel, { model });

    const report = screen.getByTestId('result-report');
    const structure = within(report).getByTestId('value-struct');
    for (const field of ['count', 'mean', 'smallest', 'largest', 'worst_deviation']) {
      expect(structure.textContent).toContain(field);
    }
    expect(structure.textContent).toContain('-0.25');

    const limits = within(screen.getByTestId('result-limits')).getByTestId('value-opaque');
    expect(limits.textContent).toContain('[9.75, 10.25]');
    expect(limits.textContent).toContain('width');

    expect(screen.getByTestId('result-pass').textContent).toContain('true');
    expect(screen.getByTestId('result-reason').textContent).toContain('within limits');
  });
});
