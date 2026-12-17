// A setting that matters only while another input has some values
// (`applies_when`, P30): the properties leave it out until then, show it when
// it is set anyway, and a search finds it always.
import { fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import type { InputDefinition } from '$lib/bindings/InputDefinition';

async function ready(bindings: Record<string, unknown> = {}) {
  const backend = new FakeBackend();
  const threshold = backend.catalog.nodes.find((n) => n.definition.id === 'std.image.threshold')!.definition;
  threshold.inputs.push(
    { id: 'limit', display_name: 'Limit', description: '', type: 'core.bool', default: false } as unknown as InputDefinition,
    { id: 'ceiling', display_name: 'Ceiling', description: '', type: 'core.float', default: 64, applies_when: { input: 'limit', is: [true] } } as unknown as InputDefinition,
  );
  const node = backend.doc.workflow.nodes.threshold as { inputs: Record<string, unknown> };
  Object.assign(node.inputs, bindings);
  const model = new AppModel(backend);
  await model.init();
  render(App, { model });
  model.select(['threshold']);
  await tick();
  return model;
}

describe('a conditional setting', () => {
  it('is left out while the input it depends on has none of its values', async () => {
    await ready();
    expect(await screen.findByTestId('inspector-input-limit')).toBeTruthy();
    expect(screen.queryByTestId('inspector-input-ceiling')).toBeNull();
  });

  it('is shown while the input it depends on has one of them', async () => {
    await ready({ limit: { const: true } });
    expect(await screen.findByTestId('inspector-input-ceiling')).toBeTruthy();
  });

  it('is shown when it is set although it does not matter now', async () => {
    await ready({ ceiling: { const: 32 } });
    expect(await screen.findByTestId('inspector-input-ceiling')).toBeTruthy();
  });

  it('is found by a search', async () => {
    await ready();
    await fireEvent.input(await screen.findByTestId('find-property'), { target: { value: 'ceil' } });
    expect(await screen.findByTestId('inspector-input-ceiling')).toBeTruthy();
  });
});

describe('settings not used now', () => {
  it('are counted, and shown on request', async () => {
    await ready();
    const line = await screen.findByTestId('show-unused-inputs');
    expect(line.textContent).toContain('1 setting not used');
    await fireEvent.click(line);
    expect(await screen.findByTestId('inspector-input-ceiling')).toBeTruthy();
  });
});
