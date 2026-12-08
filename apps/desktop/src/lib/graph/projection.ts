// Turns a document snapshot into what the graph editor draws.
//
// Pure functions: given the workflow, the layout, the backend's node
// definitions, diagnostics and the last run, they produce plain node and edge
// descriptions. Everything shown for a node comes from its *definition* —
// there is no per-node-type code here or anywhere else in the frontend.

import type { CatalogNode } from '$lib/bindings/CatalogNode';
import type { Diagnostic } from '$lib/bindings/Diagnostic';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { NodeError } from '$lib/bindings/NodeError';
import type { NodeId } from '$lib/bindings/NodeId';
import type { NodeStatus } from '$lib/bindings/NodeStatus';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { PortId } from '$lib/bindings/PortId';
import type { RunView } from '$lib/bindings/RunView';
import type { TypeId } from '$lib/bindings/TypeId';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { formatLiteral, formatValue } from '$lib/format';

export type BindingKind = 'default' | 'unbound' | 'const' | 'connection' | 'input';

export interface InputRow {
  id: PortId;
  name: string;
  type: TypeId | null;
  description: string;
  kind: BindingKind;
  /** Text shown next to the port: the constant, the default, the input id. */
  detail: string;
  hasError: boolean;
}

export interface OutputRow {
  id: PortId;
  name: string;
  type: TypeId | null;
  description: string;
  /** Value from the last run, if the node executed. */
  value: ValueSummary | null;
  valueText: string;
  hasImage: boolean;
  published: boolean;
}

export interface NodeView extends Record<string, unknown> {
  nodeId: NodeId;
  typeId: NodeTypeId;
  title: string;
  category: string;
  description: string;
  extension: string | null;
  /** False when the node's type is not registered in the backend. */
  known: boolean;
  collapsed: boolean;
  inputs: InputRow[];
  outputs: OutputRow[];
  errors: Diagnostic[];
  warnings: Diagnostic[];
  status: NodeStatus | null;
  durationNs: number | null;
  runError: NodeError | null;
  /** The run shown is older than the current workflow. */
  stale: boolean;
}

export interface FlowNode {
  id: NodeId;
  type: 'ov';
  position: { x: number; y: number };
  data: NodeView;
}

export interface FlowEdge {
  /** `<target node>:<target port>` — an input has at most one connection. */
  id: string;
  source: NodeId;
  sourceHandle: PortId;
  target: NodeId;
  targetHandle: PortId;
  class?: string;
}

export interface Graph {
  nodes: FlowNode[];
  edges: FlowEdge[];
}

export function edgeId(node: NodeId, port: PortId): string {
  return `${node}:${port}`;
}

/** The inverse of `edgeId`; port ids cannot contain `:`. */
export function parseEdgeId(id: string): { node: NodeId; port: PortId } | null {
  const split = id.lastIndexOf(':');
  if (split <= 0) return null;
  return { node: id.slice(0, split), port: id.slice(split + 1) };
}

export function projectGraph(
  doc: DocumentState,
  definitions: ReadonlyMap<NodeTypeId, CatalogNode>,
  run: RunView | null,
): Graph {
  const stale = run !== null && run.revision !== doc.revision;
  const reports = new Map((run?.report.nodes ?? []).map((report) => [report.node, report]));
  const published = new Set(
    Object.values(doc.workflow.outputs).map((o) => edgeId(o!.source.node, o!.source.port)),
  );
  const nodes: FlowNode[] = [];
  const edges: FlowEdge[] = [];

  for (const [nodeId, instance] of Object.entries(doc.workflow.nodes)) {
    if (!instance) continue;
    const entry = definitions.get(instance.type);
    const definition = entry?.definition;
    const diagnostics = doc.diagnostics.filter((d) => d.location.node === nodeId);
    const portHasError = (port: PortId) =>
      diagnostics.some((d) => d.severity === 'error' && d.location.port === port);
    const bindings = instance.inputs ?? {};

    // Ports come from the definition. For an unregistered type the only
    // thing known is which ports the workflow binds.
    const inputPorts = definition
      ? definition.inputs.map((p) => ({ ...p, type: p.type as TypeId | null }))
      : Object.keys(bindings).map((id) => ({
          id,
          display_name: id,
          description: '',
          type: null,
          default: null,
        }));

    const inputs: InputRow[] = inputPorts.map((port) => {
      const binding = bindings[port.id];
      let kind: BindingKind;
      let detail: string;
      if (!binding) {
        kind = port.default === null ? 'unbound' : 'default';
        detail = port.default === null ? '' : formatLiteral(port.default);
      } else if ('const' in binding) {
        kind = 'const';
        detail = formatLiteral(binding.const);
      } else if ('input' in binding) {
        kind = 'input';
        detail = binding.input;
      } else {
        kind = 'connection';
        detail = `${binding.connection.node}.${binding.connection.port}`;
        edges.push({
          id: edgeId(nodeId, port.id),
          source: binding.connection.node,
          sourceHandle: binding.connection.port,
          target: nodeId,
          targetHandle: port.id,
          class: portHasError(port.id) ? 'ov-edge-error' : undefined,
        });
      }
      return {
        id: port.id,
        name: port.display_name,
        type: port.type,
        description: port.description,
        kind,
        detail,
        hasError: portHasError(port.id),
      };
    });

    const results = run?.node_outputs[nodeId] ?? [];
    const outputs: OutputRow[] = (definition?.outputs ?? []).map((port) => {
      const result = results.find((r) => r.port === port.id);
      return {
        id: port.id,
        name: port.display_name,
        type: port.type,
        description: port.description,
        value: result?.value ?? null,
        valueText: result ? formatValue(result.value) : '',
        hasImage: Boolean(result?.image),
        published: published.has(edgeId(nodeId, port.id)),
      };
    });

    const report = reports.get(nodeId);
    const layout = doc.layout.nodes[nodeId];
    nodes.push({
      id: nodeId,
      type: 'ov',
      position: { x: layout?.x ?? 0, y: layout?.y ?? 0 },
      data: {
        nodeId,
        typeId: instance.type,
        title: definition?.display_name ?? instance.type,
        category: definition?.category ?? '',
        description: definition?.description ?? '',
        extension: entry?.extension ?? null,
        known: definition !== undefined,
        collapsed: layout?.collapsed ?? false,
        inputs,
        outputs,
        errors: diagnostics.filter((d) => d.severity === 'error'),
        warnings: diagnostics.filter((d) => d.severity === 'warning'),
        status: report?.status ?? null,
        durationNs: report && report.status !== 'skipped' ? report.duration_ns : null,
        runError: report?.error ?? null,
        stale,
      },
    });
  }
  return { nodes, edges };
}

export interface LibraryGroup {
  category: string;
  nodes: CatalogNode[];
}

/**
 * Groups node definitions by category for the node library, keeping only
 * those matching the search text (name, id, category or description).
 */
export function groupLibrary(nodes: readonly CatalogNode[], search: string): LibraryGroup[] {
  const needle = search.trim().toLowerCase();
  const groups = new Map<string, CatalogNode[]>();
  for (const node of nodes) {
    const d = node.definition;
    const haystack = `${d.display_name} ${d.id} ${d.category} ${d.description}`.toLowerCase();
    if (needle && !haystack.includes(needle)) continue;
    const category = d.category || 'Uncategorised';
    const group = groups.get(category) ?? [];
    group.push(node);
    groups.set(category, group);
  }
  return [...groups.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([category, members]) => ({
      category,
      nodes: members.sort((a, b) => a.definition.display_name.localeCompare(b.definition.display_name)),
    }));
}
