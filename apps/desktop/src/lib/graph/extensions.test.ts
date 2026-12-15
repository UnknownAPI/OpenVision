// Extension compatibility (P148): every node the catalog registers, the example
// extensions' as much as the built-ins, is drawn by the one generic renderer with
// its name and every port, and its type's name and the extension it comes from are
// known to the window. No node type has code of its own in the frontend.
import { render } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { fixtures } from '../../test/fake-backend';
import GenericNode from './GenericNode.svelte';
import { heldView } from './projection';
import { nodeRenderers } from '$lib/extensibility/registry';

const catalog = fixtures.catalog();
const types = new Map(catalog.types.map((t) => [t.id, t]));

describe('nodes of extensions', () => {
  it('the catalog has nodes of the example extensions', () => {
    const fromExamples = catalog.nodes.filter((n) => n.extension.startsWith('example.'));
    expect(fromExamples.length).toBeGreaterThan(10);
    for (const node of catalog.nodes) expect(catalog.extensions.map((e) => e.id)).toContain(node.extension);
  });

  it('draws every registered node with its name and every port', () => {
    for (const { definition } of catalog.nodes) {
      const view = heldView('n1', definition.display_name, definition, types);
      expect(view.known, definition.id).toBe(true);
      const { container, unmount } = render(GenericNode, { data: view, selected: false, held: true });
      const text = container.textContent ?? '';
      expect(text, definition.id).toContain(definition.display_name);
      for (const port of [...definition.inputs, ...definition.outputs]) expect(text, `${definition.id}.${port.id}`).toContain(port.display_name);
      unmount();
    }
  });

  it('gives no built-in node type a renderer of its own (an extension may register one)', () => {
    expect(nodeRenderers.entries()).toEqual([]);
  });
});
