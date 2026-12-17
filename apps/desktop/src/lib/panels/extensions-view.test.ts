// The Extensions view (P27): what is installed, from the catalog alone.
import { render, screen, within } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { FakeBackend } from '../../test/fake-backend';
import { AppModel } from '$lib/state/app.svelte';
import { sideViews } from '$lib/shell/views';
import ExtensionsView from './ExtensionsView.svelte';

describe('the Extensions view', () => {
  it('lists every extension of the catalog with its version, licence and nodes', async () => {
    const model = new AppModel(new FakeBackend());
    await model.init();
    const catalog = model.catalog!;
    render(ExtensionsView, { model });
    for (const extension of catalog.extensions) {
      const entry = screen.getByTestId(`extension-${extension.id}`);
      expect(entry.textContent).toContain(extension.name);
      expect(within(entry).getByTestId('extension-licence').textContent).toBe(extension.license);
      const nodes = catalog.nodes.filter((n) => n.extension === extension.id).length;
      expect(entry.textContent).toContain(`${nodes} node${nodes === 1 ? '' : 's'}`);
    }
    expect(screen.getByTestId('extensions-view').textContent).toContain(`${catalog.nodes.length} node types`);
  });

  it('is a view of the left panel, after those that were there', () => {
    const ids = sideViews().map((v) => v.id);
    expect(ids.indexOf('extensions')).toBe(ids.indexOf('learn') + 1);
  });
});
