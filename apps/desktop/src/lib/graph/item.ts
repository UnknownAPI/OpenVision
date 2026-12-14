// Something of the library that can become a node: a registered type, a
// subgraph to call, a structured operation. Each is added by one command.
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { NodeDefinition } from '$lib/bindings/NodeDefinition';
import type { Position } from '$lib/bindings/Position';
import type { SubgraphId } from '$lib/bindings/SubgraphId';

export interface Item {
  kind: 'node' | 'subgraph' | 'operation';
  id: string;
  name: string;
  /** Known before the backend was asked: that of a registered type. */
  definition: NodeDefinition | null;
}

export function addCommand(item: Item, id: string | null = null, position: Position | null = null, within: SubgraphId | null = null): EditCommand {
  if (item.kind === 'node') return { op: 'add_node', node_type: item.id, id, position };
  if (item.kind === 'subgraph') return { op: 'insert_node', id, node: { call: item.id }, position };
  return { op: 'add_operation', operation: item.id, within, id, position };
}
