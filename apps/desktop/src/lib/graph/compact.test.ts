// The compact presentation of a node (P73): folded, any node the catalog has
// is its name and the ports that are connected, drawn by the one generic
// renderer; every port keeps its handle so that connections still end there.
import { render } from '@testing-library/svelte';
import { describe, expect, it } from 'vitest';
import { FakeBackend, fixtures } from '../../test/fake-backend';
import GenericNode from './GenericNode.svelte';
import { heldView, projectGraph } from './projection';

const catalog = fixtures.catalog();
const types = new Map(catalog.types.map((t) => [t.id, t]));

describe('a folded node', () => {
  it('of every registered type shows its name, no port rows, and a handle for every port', () => {
    for (const { definition } of catalog.nodes) {
      const view = { ...heldView('n1', definition.display_name, definition, types), collapsed: true };
      const { container, unmount } = render(GenericNode, { data: view, selected: false, held: true });
      expect(container.textContent, definition.id).toContain(definition.display_name);
      expect(container.querySelectorAll('[data-testid^="input-"], [data-testid^="output-"]'), definition.id).toHaveLength(0);
      expect(container.querySelectorAll('[data-held-port]'), definition.id).toHaveLength(definition.inputs.length + definition.outputs.length);
      expect(container.querySelector('.ov-node')?.getAttribute('data-collapsed'), definition.id).toBe('true');
      unmount();
    }
  });

  it('names the connected ports only; the others are there and not seen', () => {
    const doc = new FakeBackend().doc;
    const definitions = new Map(catalog.nodes.map((n) => [n.definition.id, n]));
    const graph = projectGraph({ ...doc, layout: { ...doc.layout, nodes: { ...doc.layout.nodes, threshold: { x: 0, y: 0, collapsed: true } } } }, definitions, null, types);
    const threshold = graph.nodes.find((n) => n.id === 'threshold')!.data;
    expect(threshold.collapsed).toBe(true);
    // The image comes from invert and goes on to count; the threshold is an input of the workflow.
    expect(threshold.outputs.find((p) => p.id === 'image')?.connected).toBe(true);
    const { container } = render(GenericNode, { data: threshold, selected: false, held: true });
    const named = container.querySelector('[data-testid="folded-ports"]')?.textContent ?? '';
    expect(named).toContain('Image');
    expect(named).not.toContain('Threshold');
    const hidden = [...container.querySelectorAll('[data-held-port].folded')].map((e) => e.getAttribute('data-port'));
    expect(hidden).toEqual(['threshold', 'mode']);
  });
});
