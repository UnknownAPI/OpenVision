// What Svelte Flow is given. It tells changed nodes and edges from unchanged
// ones by identity, and holds what belongs to the hand alone: what was
// measured, what is selected, and where a node being dragged is right now.
import type { Edge, Node } from '@xyflow/svelte';
import type { FlowEdge, FlowNode } from './projection';

/** Above this many nodes only those in view are drawn. */
export const DRAW_ALL_UP_TO = 150;

const kept = <T>(before: T[], after: T[]): T[] => (before.length === after.length && after.every((item, i) => item === before[i]) ? before : after);

/** The projected nodes as the canvas shows them, each unchanged one as it was. */
export function showNodes(shown: Node[], projected: readonly FlowNode[]): Node[] {
  const previous = new Map(shown.map((node) => [node.id, node]));
  const next = projected.map((node): Node => {
    const old = previous.get(node.id);
    if (!old) return { ...node, selected: false };
    // A node in the hand stays there: an answer to something else may arrive
    // before it is dropped.
    const position = old.dragging ? old.position : node.position;
    if (old.data === node.data && old.type === node.type && old.position.x === position.x && old.position.y === position.y) return old;
    return { ...old, ...node, position, selected: old.selected ?? false };
  });
  return kept(shown, next);
}

/** The projected edges as the canvas shows them; a selected one stays selected. */
export function showEdges(shown: Edge[], projected: readonly FlowEdge[]): Edge[] {
  const previous = new Map(shown.map((edge) => [edge.id, edge]));
  const next = projected.map((edge): Edge => {
    const old = previous.get(edge.id);
    const same =
      old !== undefined &&
      old.source === edge.source &&
      old.target === edge.target &&
      old.sourceHandle === edge.sourceHandle &&
      old.targetHandle === edge.targetHandle &&
      old.class === edge.class;
    return same ? old : { ...edge };
  });
  return kept(shown, next);
}

/** The nodes with exactly `ids` selected. */
export function selectNodes(shown: Node[], ids: ReadonlySet<string>): Node[] {
  return kept(
    shown,
    shown.map((node) => ((node.selected ?? false) === ids.has(node.id) ? node : { ...node, selected: ids.has(node.id) })),
  );
}
