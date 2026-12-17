// Two versions of a graph drawn over each other. What differs comes from the
// session (`DocumentChanges::graphs`); this only says where it is drawn.
import type { ComparedConnection } from '$lib/bindings/ComparedConnection';
import type { ComparedGraph } from '$lib/bindings/ComparedGraph';
import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
import { edgeId } from './projection';

/** What differs in one graph (`null`: the workflow's own), if anything does. */
export function comparedGraph(found: DocumentChanges | null, graph: string | null): ComparedGraph | null {
  return found?.graphs.find((g) => (g.function ?? null) === graph) ?? null;
}

/** The edges of the open version that the other one has not, by their ids. */
export function addedEdges(compared: ComparedGraph | null): ReadonlySet<string> {
  return new Set((compared?.added_connections ?? []).map((c) => edgeId(c.to_node, c.to_port)));
}

/** The size of a node that is drawn only as it was: its name and the ports its old connections used. */
export const GHOST = { width: 224, head: 40, row: 20 };

export interface Ghost {
  id: string;
  title: string;
  x: number;
  y: number;
  height: number;
  /** The ports its connections used, in the order they are drawn, inputs first. */
  inputs: string[];
  outputs: string[];
}

/** The nodes only the other version has, where they stood there. */
export function ghostsOf(compared: ComparedGraph | null): Ghost[] {
  const wires = compared?.removed_connections ?? [];
  return (compared?.removed_nodes ?? []).map((node) => {
    const inputs = [...new Set(wires.filter((w) => w.to_node === node.id).map((w) => w.to_port))].sort();
    const outputs = [...new Set(wires.filter((w) => w.from_node === node.id).map((w) => w.from_port))].sort();
    return { id: node.id, title: node.title, x: node.x, y: node.y, height: GHOST.head + (inputs.length + outputs.length) * GHOST.row + 6, inputs, outputs };
  });
}

/** Where a port of a ghost is, in the coordinates of the graph. */
export function ghostPort(ghost: Ghost, port: string, side: 'in' | 'out'): { x: number; y: number } | null {
  const at = side === 'in' ? ghost.inputs.indexOf(port) : ghost.outputs.indexOf(port);
  if (at < 0) return null;
  const row = side === 'in' ? at : ghost.inputs.length + at;
  return { x: ghost.x + (side === 'in' ? 0 : GHOST.width), y: ghost.y + GHOST.head + row * GHOST.row + GHOST.row / 2 };
}

/** Where a port of a node of the open version is drawn; `null` if it is not. */
export type Locate = (node: string, port: string, side: 'in' | 'out') => { x: number; y: number } | null;

export interface RemovedWire {
  /** The id the edge had: `<target node>:<target port>`. */
  id: string;
  from: { x: number; y: number };
  to: { x: number; y: number };
}

/** The connections only the other version has, from port to port; one whose end is nowhere is left out. */
export function removedWires(compared: ComparedGraph | null, ghosts: readonly Ghost[], locate: Locate): RemovedWire[] {
  const byId = new Map(ghosts.map((g) => [g.id, g]));
  const end = (node: string, port: string, side: 'in' | 'out') => {
    const ghost = byId.get(node);
    return ghost ? ghostPort(ghost, port, side) : locate(node, port, side);
  };
  return (compared?.removed_connections ?? []).flatMap((c: ComparedConnection) => {
    const [from, to] = [end(c.from_node, c.from_port, 'out'), end(c.to_node, c.to_port, 'in')];
    return from && to ? [{ id: edgeId(c.to_node, c.to_port), from, to }] : [];
  });
}

/** A wire from an output to an input, bent as the canvas bends its own. */
export function bend(from: { x: number; y: number }, to: { x: number; y: number }): string {
  const reach = Math.max(40, Math.abs(to.x - from.x) / 2);
  return `M ${from.x} ${from.y} C ${from.x + reach} ${from.y}, ${to.x - reach} ${to.y}, ${to.x} ${to.y}`;
}
