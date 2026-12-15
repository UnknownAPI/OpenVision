// Renaming a node in place (P133): F2 or a click on its identifier, Enter applies one
// `rename_node` command, Escape leaves everything as it was. The backend rewrites
// everything that names the node; the window only asks.
import { fireEvent, render, screen } from '@testing-library/svelte';
import { tick } from 'svelte';
import { describe, expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';

async function ready() {
  const backend = new FakeBackend();
  const model = new AppModel(backend);
  await model.init();
  render(App, { model });
  model.select(['threshold']);
  await tick();
  return { model, backend };
}

describe('renaming a node', () => {
  it('F2 opens its identifier for writing and Enter renames it with one command', async () => {
    const { backend } = await ready();
    await fireEvent.keyDown(window, { key: 'F2', code: 'F2' });
    await tick();
    await tick();
    const field = await screen.findByTestId('rename-node-field');
    expect(document.activeElement).toBe(field);
    await fireEvent.input(field, { target: { value: 'binarize' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await tick();
    expect(backend.callsTo('applyEdit').map(([command]) => command)).toContainEqual({ op: 'rename_node', node: 'threshold', to: 'binarize' });
    expect(screen.queryByTestId('rename-node-field')).toBeNull();
  });

  it('Escape leaves it as it was and sends nothing', async () => {
    const { backend } = await ready();
    await fireEvent.click(screen.getByTestId('rename-node'));
    const field = await screen.findByTestId('rename-node-field');
    await fireEvent.input(field, { target: { value: 'other' } });
    await fireEvent.keyDown(field, { key: 'Escape' });
    await tick();
    expect(screen.queryByTestId('rename-node-field')).toBeNull();
    expect(backend.callsTo('applyEdit')).toEqual([]);
  });
});
