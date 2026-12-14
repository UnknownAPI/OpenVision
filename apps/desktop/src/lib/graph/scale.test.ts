// Large graphs: one change of one node is one node drawn again, whatever the
// size of the graph. Counted by identity, which is what Svelte and Svelte
// Flow go by; how long it takes in the window is measured by
// `e2e/interaction.mjs`.
import { describe, expect, it } from 'vitest';
import { AppModel } from '$lib/state/app.svelte';
import type { DocumentState } from '$lib/bindings/DocumentState';
import { showNodes } from '$lib/graph/flow';
import { FakeBackend, fixtures } from '../../test/fake-backend';

/** The example document over and over, each copy under names of its own. */
function large(copies: number): DocumentState {
  const doc = fixtures.document();
  const renamed = (text: string, i: number) => text.replace(/"node":"([^"]+)"/g, `"node":"$1_${i}"`);
  const copied = <T>(record: T, i: number): T =>
    Object.fromEntries(Object.entries(record as object).map(([id, value]) => [`${id}_${i}`, JSON.parse(renamed(JSON.stringify(value), i)) as unknown])) as T;
  const all = <T>(record: T): T => Object.assign({}, ...Array.from({ length: copies }, (_, i) => copied(record, i))) as T;
  doc.workflow.nodes = all(doc.workflow.nodes);
  doc.workflow.outputs = {};
  doc.node_types = all(doc.node_types);
  doc.layout.nodes = all(doc.layout.nodes);
  return doc;
}

describe('a graph of a thousand nodes', () => {
  const doc = large(143);
  const ids = Object.keys(doc.workflow.nodes);
  const answer = (change: (doc: DocumentState) => void) => {
    const next = structuredClone(doc);
    next.revision += 1;
    change(next);
    return next;
  };
  async function shown() {
    const backend = new FakeBackend();
    backend.doc = doc;
    const model = new AppModel(backend);
    await model.init();
    expect(model.graph.nodes).toHaveLength(ids.length);
    return model;
  }
  const again = (model: AppModel, next: DocumentState) => {
    const before = model.graph;
    const canvas = showNodes([], before.nodes);
    const began = performance.now();
    model.doc = next;
    const after = model.graph;
    const drawn = showNodes(canvas, after.nodes);
    const ms = performance.now() - began;
    return {
      ms,
      same: after === before,
      views: after.nodes.filter((n) => !before.nodes.some((b) => b.data === n.data)).map((n) => n.id),
      nodes: drawn.filter((n, i) => n !== canvas[i]).map((n) => n.id),
    };
  };

  it('draws one node for a value that changed, and none for a view that moved', async () => {
    expect(ids.length).toBeGreaterThanOrEqual(1000);
    const value = again(await shown(), answer((d) => (d.workflow.nodes.threshold_70!.inputs!.threshold = { const: 200 })));
    expect(value.views).toEqual(['threshold_70']);
    expect(value.nodes).toEqual(['threshold_70']);
    const view = again(await shown(), answer((d) => (d.layout.viewport = { x: 1, y: 2, zoom: 0.7 })));
    expect(view.same).toBe(true);
    expect(view.nodes).toEqual([]);
  });

  it('moves one node without drawing its content again', async () => {
    const moved = again(await shown(), answer((d) => (d.layout.nodes.gray_5!.x += 40)));
    expect(moved.views).toEqual([]);
    expect(moved.nodes).toEqual(['gray_5']);
    if (process.env.OV_TIMES) console.log('ms', moved.ms);
  });

  it('keeps every other node when one is added or removed', async () => {
    const added = again(
      await shown(),
      answer((d) => {
        d.workflow.nodes = { a_first: structuredClone(d.workflow.nodes.threshold_0!), ...d.workflow.nodes };
        d.layout.nodes.a_first = { x: 0, y: 0 };
      }),
    );
    expect(added.views).toEqual(['a_first']);
    const removed = again(await shown(), answer((d) => delete d.workflow.nodes.compare_3));
    expect(removed.views.filter((id) => !id.endsWith('_3'))).toEqual([]);
  });
});
