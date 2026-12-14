// A key belongs to what has the focus: what the viewer has taken must not be
// done to the workflow a second time.
import { fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import { tick } from 'svelte';
import { expect, it } from 'vitest';
import App from '../../App.svelte';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';

async function shown() {
  const backend = new FakeBackend();
  backend.doc = { ...backend.doc, can_undo: true };
  const model = new AppModel(backend);
  await model.init();
  render(App, { model });
  await tick();
  return { backend, model };
}

it('undoes the workflow unless something else has taken the key', async () => {
  const { backend } = await shown();
  const viewer = screen.getByTestId('image-viewer');
  const taken = (event: Event) => event.preventDefault();
  viewer.addEventListener('keydown', taken);
  await fireEvent.keyDown(viewer, { key: 'z', ctrlKey: true });
  await new Promise((done) => setTimeout(done, 30));
  expect(backend.callsTo('undo')).toEqual([]);
  viewer.removeEventListener('keydown', taken);
  await fireEvent.keyDown(viewer, { key: 'z', ctrlKey: true });
  await waitFor(() => expect(backend.callsTo('undo')).toHaveLength(1));
});
