// Properties several nodes have in common, and what changing one of them
// changes. Read from the definitions and the document; nothing here knows a
// kind of node.
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Literal } from '$lib/bindings/Literal';
import type { NodeId } from '$lib/bindings/NodeId';
import type { NodeInstance } from '$lib/bindings/NodeInstance';
import type { PortId } from '$lib/bindings/PortId';
import type { Type } from '$lib/bindings/Type';
import type { InputRow, NodeView } from '$lib/graph/projection';
import { typesEqual } from '$lib/types';

export interface Shared {
  port: PortId;
  row: InputRow;
  type: Type;
  /** The value where all that can be set have the same. */
  value: Literal | null;
  /** The different values, as they are counted. */
  values: { value: Literal; nodes: NodeId[] }[];
  /** Nodes whose value is set here or is the default. */
  settable: NodeId[];
  /** Nodes that read it from a connection, a variable, an input or an expression: left alone. */
  elsewhere: NodeId[];
}

const same = (a: Literal | null, b: Literal | null) => JSON.stringify(a) === JSON.stringify(b);

/** What `nodes` have in common, and the names of what only some of them have. */
export function sharedOf(
  nodes: NodeView[],
  instances: Record<NodeId, NodeInstance | undefined>,
  defaultOf: (node: NodeView, port: PortId) => Literal | null,
  editable: (type: Type) => boolean,
): { shared: Shared[]; others: string[] } {
  const [first, ...rest] = nodes;
  if (!first) return { shared: [], others: [] };
  const common = first.inputs.filter((row) => {
    const type = row.type;
    return type !== null && editable(type) && rest.every((n) => n.inputs.some((r) => r.id === row.id && r.type !== null && typesEqual(r.type, type)));
  });
  const shared = common.map((row): Shared => {
    const settable: NodeId[] = [];
    const elsewhere: NodeId[] = [];
    const values: Shared['values'] = [];
    for (const node of nodes) {
      const binding = instances[node.nodeId]?.inputs?.[row.id];
      if (binding && !('const' in binding)) {
        elsewhere.push(node.nodeId);
        continue;
      }
      settable.push(node.nodeId);
      const value = binding ? binding.const : defaultOf(node, row.id);
      const known = values.find((v) => same(v.value, value));
      if (known) known.nodes.push(node.nodeId);
      else values.push({ value: value as Literal, nodes: [node.nodeId] });
    }
    return { port: row.id, row, type: row.type!, value: values.length === 1 ? values[0]!.value : null, values, settable, elsewhere };
  });
  const names = new Set(nodes.flatMap((n) => n.inputs.filter((r) => r.type !== null && editable(r.type)).map((r) => r.name)));
  for (const s of shared) names.delete(s.row.name);
  return { shared, others: [...names].sort() };
}

/** The changes `drafts` ask for: only nodes that have another value now, and never one that reads it from elsewhere. */
export function changesOf(shared: Shared[], drafts: Readonly<Record<PortId, Literal>>): EditCommand[] {
  return shared.flatMap((s) => {
    const value = drafts[s.port];
    if (value === undefined) return [];
    return s.values.filter((v) => !same(v.value, value)).flatMap((v) => v.nodes.map((node): EditCommand => ({ op: 'set_binding', node, port: s.port, binding: { const: value } })));
  });
}
