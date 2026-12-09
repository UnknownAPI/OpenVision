// Aligning and distributing selected nodes: new positions for the layout
// (`move_nodes`), computed from where the nodes are and how large Svelte
// Flow measured them. Layout only: the workflow never changes.
import type { PlacedNode } from './groups';

export type Arrangement = 'left' | 'top' | 'center-x' | 'center-y' | 'distribute-x' | 'distribute-y';

/** Size assumed for a node Svelte Flow has not measured yet. */
const UNMEASURED = { width: 220, height: 100 };

const size = (node: PlacedNode) => ({
  width: node.measured?.width ?? UNMEASURED.width,
  height: node.measured?.height ?? UNMEASURED.height,
});

/**
 * The positions `nodes` get from `arrangement`, rounded to whole canvas
 * units; nodes that do not move are left out. Fewer than two nodes (three
 * for distributing) are left where they are.
 */
export function arrange(nodes: PlacedNode[], arrangement: Arrangement): Record<string, { x: number; y: number }> {
  const moved: Record<string, { x: number; y: number }> = {};
  const set = (node: PlacedNode, x: number, y: number) => {
    const at = { x: Math.round(x), y: Math.round(y) };
    if (at.x !== Math.round(node.position.x) || at.y !== Math.round(node.position.y)) moved[node.id] = at;
  };
  if (nodes.length < 2) return moved;
  switch (arrangement) {
    case 'left': {
      const left = Math.min(...nodes.map((n) => n.position.x));
      for (const n of nodes) set(n, left, n.position.y);
      break;
    }
    case 'top': {
      const top = Math.min(...nodes.map((n) => n.position.y));
      for (const n of nodes) set(n, n.position.x, top);
      break;
    }
    case 'center-x': {
      const centre = nodes.reduce((sum, n) => sum + n.position.x + size(n).width / 2, 0) / nodes.length;
      for (const n of nodes) set(n, centre - size(n).width / 2, n.position.y);
      break;
    }
    case 'center-y': {
      const centre = nodes.reduce((sum, n) => sum + n.position.y + size(n).height / 2, 0) / nodes.length;
      for (const n of nodes) set(n, n.position.x, centre - size(n).height / 2);
      break;
    }
    case 'distribute-x':
    case 'distribute-y': {
      if (nodes.length < 3) return moved;
      const horizontal = arrangement === 'distribute-x';
      const start = (n: PlacedNode) => (horizontal ? n.position.x : n.position.y);
      const extent = (n: PlacedNode) => (horizontal ? size(n).width : size(n).height);
      const sorted = [...nodes].sort((a, b) => start(a) - start(b) || a.id.localeCompare(b.id));
      const first = sorted[0]!;
      const last = sorted[sorted.length - 1]!;
      const span = start(last) + extent(last) - start(first);
      const occupied = sorted.reduce((sum, n) => sum + extent(n), 0);
      // Equal gaps between neighbours; the outermost two stay.
      const gap = (span - occupied) / (sorted.length - 1);
      let at = start(first);
      for (const n of sorted) {
        if (horizontal) set(n, at, n.position.y);
        else set(n, n.position.x, at);
        at += extent(n) + gap;
      }
      break;
    }
  }
  return moved;
}
