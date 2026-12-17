// Something of the library that can become a node: a registered type, a
// subgraph to call, a structured operation; or a file, as the node that reads
// it. Each is added by one command, a file with what makes the node read it.
// What becomes no node is carried the same way: a sample of a dataset, and what
// a node gave. Always a reference, never pictures or data.
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { NodeDefinition } from '$lib/bindings/NodeDefinition';
import type { Position } from '$lib/bindings/Position';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { FilePort } from '$lib/properties/files';
import type { Pictured } from '$lib/shell/sample';
import type { Form } from './forms.svelte';
import type { Given } from './results';

export interface Item {
  kind: 'node' | 'subgraph' | 'operation' | 'file' | 'sample' | 'value' | 'form';
  /** Of a file: its path. */
  id: string;
  name: string;
  /** Known before the backend was asked: that of a registered type. */
  definition: NodeDefinition | null;
  /** Of a file: what reads it. */
  reader?: FilePort;
  /** It is a picture: what it takes to run a workflow with it. */
  picture?: Pictured;
  /** What a node gave. */
  value?: Given;
  /** A shape that was measured or annotated. */
  form?: Form;
}

/** It can stand in a graph. */
export const becomesNode = (item: Item) => item.kind !== 'sample' && item.kind !== 'value' && item.kind !== 'form';

export function addCommand(item: Item, id: string | null = null, position: Position | null = null, within: SubgraphId | null = null): EditCommand {
  if (item.kind === 'node') return { op: 'add_node', node_type: item.id, id, position };
  if (item.kind === 'subgraph') return { op: 'insert_node', id, node: { call: item.id }, position };
  if (item.reader) return { op: 'add_node', node_type: item.reader.definition.id, id, position };
  return { op: 'add_operation', operation: item.id, within, id, position };
}
