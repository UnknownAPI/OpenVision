import { describe, expect, it } from 'vitest';
import type { CatalogNode } from '$lib/bindings/CatalogNode';
import { fixtures } from '../../test/fake-backend';
import { edgeId, groupLibrary, parseEdgeId, projectGraph } from './projection';

function definitions(nodes: CatalogNode[] = fixtures.catalog().nodes) {
  return new Map(nodes.map((node) => [node.definition.id, node]));
}

const find = (graph: ReturnType<typeof projectGraph>, id: string) => {
  const node = graph.nodes.find((n) => n.id === id);
  if (!node) throw new Error(`no node ${id}`);
  return node.data;
};

describe('projectGraph', () => {
  it('draws every node and connection of the example workflow', () => {
    const graph = projectGraph(fixtures.document(), definitions(), null);
    expect(graph.nodes.map((n) => n.id).sort()).toEqual(['compare', 'count', 'gray', 'invert', 'load', 'ratio', 'threshold']);
    expect(graph.edges).toHaveLength(7);
    expect(graph.edges).toContainEqual({
      id: 'invert:image',
      source: 'gray',
      sourceHandle: 'image',
      target: 'invert',
      targetHandle: 'image',
      class: undefined,
    });
  });

  it('takes positions from the layout, not from the workflow', () => {
    const doc = fixtures.document();
    const graph = projectGraph(doc, definitions(), null);
    for (const node of graph.nodes) {
      expect(node.position).toEqual({ x: doc.layout.nodes[node.id]?.x, y: doc.layout.nodes[node.id]?.y });
    }
    delete doc.layout.nodes.gray;
    expect(projectGraph(doc, definitions(), null).nodes.find((n) => n.id === 'gray')?.position).toEqual({ x: 0, y: 0 });
  });

  it('renders the example extension node purely from its backend definition', () => {
    const catalog = fixtures.catalog();
    const invert = catalog.nodes.find((n) => n.definition.id === 'example.image.invert');
    expect(invert?.extension).toBe('example.imaging');

    const view = find(projectGraph(fixtures.document(), definitions(), null), 'invert');
    expect(view.known).toBe(true);
    expect(view.title).toBe(invert?.definition.display_name);
    expect(view.description).toBe(invert?.definition.description);
    expect(view.extension).toBe('example.imaging');
    expect(view.inputs.map((p) => [p.id, p.type, p.kind])).toEqual([['image', 'core.image', 'connection']]);
    expect(view.outputs.map((p) => [p.id, p.type])).toEqual([['image', 'core.image']]);
  });

  it('marks diagnostic outputs from the backend definition (ADR 0045)', () => {
    const doc = fixtures.document();
    doc.workflow.nodes.contrast = { type: 'example.contrast_map', type_version: 1, inputs: {} };
    const view = find(projectGraph(doc, definitions(), null), 'contrast');
    expect(view.outputs.map((p) => [p.id, p.diagnostic])).toEqual([
      ['map', null],
      ['histogram', 'full'],
    ]);
  });

  it('says which diagnostic outputs the last run did not compute', () => {
    const doc = fixtures.document();
    doc.workflow.nodes.contrast = { type: 'example.contrast_map', type_version: 1, inputs: {} };
    const run = fixtures.run();
    run.revision = doc.revision;
    run.report.nodes.push({
      node: 'contrast',
      node_type: 'example.contrast_map',
      ready_ns: 0,
      started_ns: 0,
      thread: 0,
      status: 'ok',
      duration_ns: 1,
      exclusive_duration_ns: 1,
      error: null,
      nested: [],
      omitted_diagnostics: ['histogram'],
    });
    const view = find(projectGraph(doc, definitions(), run), 'contrast');
    expect(view.outputs.map((p) => [p.id, p.omitted])).toEqual([
      ['map', false],
      ['histogram', true],
    ]);
  });

  it('marks advanced inputs and carries their declared range', () => {
    const doc = fixtures.document();
    doc.workflow.nodes.contrast = { type: 'example.contrast_map', type_version: 1, inputs: {} };
    const view = find(projectGraph(doc, definitions(), null), 'contrast');
    const reach = view.inputs.find((p) => p.id === 'reach');
    expect(reach).toMatchObject({ advanced: true, range: { min: 1, max: 8 }, kind: 'default' });
    expect(view.inputs.find((p) => p.id === 'image')).toMatchObject({ advanced: false, range: null });
  });

  it('renders a node type it has never seen from a definition alone', () => {
    // A definition no frontend code knows about, as a new extension would add.
    const custom: CatalogNode = {
      extension: 'acme.gauging',
      definition: {
        id: 'acme.gauge.edge_distance',
        version: 3,
        display_name: 'Edge Distance',
        description: 'Distance between two edges.',
        category: 'Measure/Acme',
        type_params: [],
        inputs: [
          { id: 'image', display_name: 'Image', description: '', type: 'core.image', default: null },
          { id: 'tolerance', display_name: 'Tolerance', description: 'In millimetres.', type: 'core.float', default: 0.05 },
          { id: 'roi', display_name: 'Region', description: '', type: 'acme.region', default: null },
        ],
        outputs: [{ id: 'distance', display_name: 'Distance', description: '', type: 'acme.length' }],
        capabilities: { stateful: false, deterministic: true, side_effects: false, reads_files: false },
      },
    };
    const doc = fixtures.emptyDocument();
    doc.workflow.nodes = {
      gauge: { type: 'acme.gauge.edge_distance', type_version: 3, inputs: { roi: { input: 'region' } } },
    };
    const view = find(projectGraph(doc, definitions([custom]), null), 'gauge');
    expect(view.title).toBe('Edge Distance');
    expect(view.category).toBe('Measure/Acme');
    expect(view.inputs).toMatchObject([
      { id: 'image', type: 'core.image', kind: 'unbound', detail: '' },
      { id: 'tolerance', type: 'core.float', kind: 'default', detail: '0.05' },
      { id: 'roi', type: 'acme.region', kind: 'input', detail: 'region' },
    ]);
    expect(view.outputs).toMatchObject([{ id: 'distance', type: 'acme.length', value: null }]);
  });

  it('shows how each input is bound', () => {
    const doc = fixtures.document();
    const threshold = doc.workflow.nodes.threshold;
    if (!threshold?.inputs) throw new Error('fixture changed');
    const before = find(projectGraph(doc, definitions(), null), 'threshold');
    expect(before.inputs.find((p) => p.id === 'threshold')).toMatchObject({ kind: 'input', detail: 'threshold' });

    threshold.inputs.threshold = { const: 200 };
    const after = find(projectGraph(doc, definitions(), null), 'threshold');
    expect(after.inputs.find((p) => p.id === 'threshold')).toMatchObject({ kind: 'const', detail: '200' });

    delete threshold.inputs.threshold;
    const unbound = find(projectGraph(doc, definitions(), null), 'threshold');
    expect(unbound.inputs.find((p) => p.id === 'threshold')?.kind).toMatch(/default|unbound/);
  });

  it('marks published outputs', () => {
    const graph = projectGraph(fixtures.document(), definitions(), null);
    expect(find(graph, 'compare').outputs.find((p) => p.id === 'result')?.published).toBe(true);
    expect(find(graph, 'invert').outputs.find((p) => p.id === 'image')?.published).toBe(false);
  });

  it('attaches validation problems to nodes, ports and connections', () => {
    const graph = projectGraph(fixtures.brokenDocument(), definitions(), null);

    const ghost = find(graph, 'ghost');
    expect(ghost.known).toBe(false);
    expect(ghost.title).toBe('missing.vendor.node');
    expect(ghost.inputs.map((p) => [p.id, p.type, p.kind, p.detail])).toEqual([['x', null, 'const', '1']]);
    expect(ghost.outputs).toEqual([]);
    expect(ghost.errors.map((d) => d.code)).toEqual(['unknown-node-type']);
    expect(ghost.missing).toBeNull();

    // A node of an extension that is not installed is a placeholder with
    // what the workflow says: its constants and the outputs read from it.
    const blobs = find(graph, 'blobs');
    expect(blobs.known).toBe(false);
    expect(blobs.errors.map((d) => d.code)).toEqual(['extension-missing']);
    expect(blobs.missing).toMatchObject({ extension: 'acme.vision', recorded_version: '2.1.0', node_type: 'acme.vision.blobs' });
    expect(blobs.missingText).toContain('acme.vision');
    expect(blobs.inputs.map((p) => [p.id, p.kind, p.detail])).toEqual([['min_area', 'const', '12']]);
    expect(blobs.outputs.map((p) => [p.id, p.published])).toEqual([['count', true]]);

    const gray = find(graph, 'gray');
    expect(gray.errors.map((d) => d.code)).toEqual(['missing-input']);
    expect(gray.inputs.find((p) => p.id === 'image')).toMatchObject({ kind: 'unbound', hasError: true });

    const compare = find(graph, 'compare');
    expect(compare.inputs.find((p) => p.id === 'a')?.hasError).toBe(true);
    expect(compare.inputs.find((p) => p.id === 'b')?.hasError).toBe(false);
    expect(graph.edges.find((e) => e.id === 'compare:a')?.class).toBe('ov-edge-error');
  });

  it('shows execution status, timings and values of a run', () => {
    const doc = fixtures.document();
    const run = fixtures.run();
    run.revision = doc.revision;
    const firstReport = run.report.nodes[0];
    if (!firstReport) throw new Error('fixture changed');
    firstReport.duration_ns = 1_040_000;
    const graph = projectGraph(doc, definitions(), run);

    for (const node of graph.nodes) {
      expect(node.data.status).toBe('ok');
      expect(node.data.stale).toBe(false);
    }
    expect(find(graph, firstReport.node).durationNs).toBe(1_040_000);
    expect(find(graph, 'count').outputs.find((p) => p.id === 'count')).toMatchObject({ value: 12, valueText: '12', hasImage: false });
    expect(find(graph, 'invert').outputs.find((p) => p.id === 'image')).toMatchObject({ hasImage: true });
    expect(find(graph, 'compare').outputs.find((p) => p.id === 'result')?.value).toBe(true);
  });

  it('shows which node failed and which were skipped', () => {
    const doc = fixtures.document();
    const run = fixtures.failedRun();
    run.revision = doc.revision;
    const graph = projectGraph(doc, definitions(), run);
    const load = find(graph, 'load');
    expect(load.status).toBe('failed');
    expect(load.runError?.message).toBeTruthy();
    expect(find(graph, 'gray').status).toBe('skipped');
    expect(find(graph, 'gray').durationNs).toBeNull();
    expect(find(graph, 'gray').outputs[0]?.value).toBeNull();
  });

  it('flags results computed from an earlier revision', () => {
    const doc = fixtures.document();
    const run = fixtures.run();
    run.revision = doc.revision - 1;
    expect(find(projectGraph(doc, definitions(), run), 'load').stale).toBe(true);
  });
});

describe('edge ids', () => {
  it('round-trip, including node ids that contain dots and dashes', () => {
    expect(parseEdgeId(edgeId('a.b-c_2', 'port_1'))).toEqual({ node: 'a.b-c_2', port: 'port_1' });
    expect(parseEdgeId('nocolon')).toBeNull();
  });
});

describe('groupLibrary', () => {
  const nodes = fixtures.catalog().nodes;

  it('groups every registered node by category, sorted', () => {
    const groups = groupLibrary(nodes, '');
    expect(groups.flatMap((g) => g.nodes)).toHaveLength(nodes.length);
    expect(groups.map((g) => g.category)).toEqual([...groups.map((g) => g.category)].sort((a, b) => a.localeCompare(b)));
    const example = groups.find((g) => g.category === 'Image/Example');
    expect(example?.nodes.map((n) => n.definition.id)).toEqual(['example.contrast_map', 'example.count_drawn', 'example.image.flip', 'example.image.invert', 'example.image.tone']);
  });

  it('searches names, ids, categories and descriptions', () => {
    const ids = (search: string) => groupLibrary(nodes, search).flatMap((g) => g.nodes.map((n) => n.definition.id));
    expect(ids('example.image')).toEqual(['example.image.flip', 'example.image.invert', 'example.image.tone']);
    expect(ids('GRAYSCALE')).toContain('std.image.to_grayscale');
    expect(ids('logic').every((id) => id.startsWith('std.logic.'))).toBe(true);
    expect(ids('no such node')).toEqual([]);
  });
});
