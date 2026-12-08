// The connection being dragged on the canvas, and which ports it may end at.
//
// The frontend does not decide type compatibility. When a drag starts it
// asks the backend, which tries every candidate with the real compiler; the
// answer is kept here for as long as the drag lasts. Until the answer
// arrives every port is treated as possible.

import type { NodeId } from '$lib/bindings/NodeId';
import type { PortDirection } from '$lib/bindings/PortDirection';
import type { PortId } from '$lib/bindings/PortId';
import type { PortRef } from '$lib/bindings/PortRef';

export interface PendingConnection {
  node: NodeId;
  port: PortId;
  /** The side of the node the drag started from. */
  direction: PortDirection;
  /** `node:port` keys of the compatible counterparts; null while unknown. */
  candidates: ReadonlySet<string> | null;
}

export type PortFeedback = 'idle' | 'origin' | 'candidate' | 'incompatible';

export const portKey = (node: NodeId, port: PortId) => `${node}:${port}`;

export const connection = $state<{ pending: PendingConnection | null }>({ pending: null });

export function beginConnection(node: NodeId, port: PortId, direction: PortDirection): void {
  connection.pending = { node, port, direction, candidates: null };
}

/** Stores the backend's answer, unless the drag it belongs to is over. */
export function setCandidates(node: NodeId, port: PortId, candidates: readonly PortRef[]): void {
  const pending = connection.pending;
  if (!pending || pending.node !== node || pending.port !== port) return;
  connection.pending = { ...pending, candidates: new Set(candidates.map((c) => portKey(c.node, c.port))) };
}

export function endConnection(): void {
  connection.pending = null;
}

/** How a port should present itself during the current drag. */
export function portFeedback(node: NodeId, port: PortId, side: PortDirection): PortFeedback {
  const pending = connection.pending;
  if (!pending) return 'idle';
  if (pending.node === node && pending.port === port && pending.direction === side) return 'origin';
  if (pending.candidates === null) return 'idle';
  // A connection joins an output to an input: ports on the side the drag
  // started from are never targets.
  if (side === pending.direction) return 'incompatible';
  return pending.candidates.has(portKey(node, port)) ? 'candidate' : 'incompatible';
}

/** Whether the drag may end at the given counterpart port. */
export function mayConnect(node: NodeId, port: PortId): boolean {
  const pending = connection.pending;
  if (!pending || pending.candidates === null) return true;
  return pending.candidates.has(portKey(node, port));
}
