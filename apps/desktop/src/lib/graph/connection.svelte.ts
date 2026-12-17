// Which ports something belongs to while it is in the hand: the end of a
// connection being drawn on the canvas, or a whole node from the library.
//
// The frontend does not decide type compatibility. When a drag starts it
// asks the backend, which answers with the rules of the real compiler; the
// answer is kept here for as long as the drag lasts. Until it arrives every
// port is treated as possible.
//
// Two workflows can be beside each other and their nodes have the same names:
// `owner` is the one it is about.

import { getContext, setContext } from 'svelte';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import type { NodeId } from '$lib/bindings/NodeId';
import type { PortDirection } from '$lib/bindings/PortDirection';
import type { PortId } from '$lib/bindings/PortId';
import type { PortRef } from '$lib/bindings/PortRef';

export interface PendingConnection {
  owner: object | null;
  node: NodeId;
  port: PortId;
  /** The side of the node the drag started from. */
  direction: PortDirection;
  /** `node:port` keys of the compatible counterparts; null while unknown. */
  candidates: ReadonlySet<string> | null;
}
/** The ports of a graph the node in the hand would connect to. */
export interface HeldNode {
  owner: object;
  inputs: ReadonlySet<string>;
  outputs: ReadonlySet<string>;
}

export type PortFeedback = 'idle' | 'origin' | 'candidate' | 'incompatible';

export const portKey = (node: NodeId, port: PortId) => `${node}:${port}`;

export const connection = $state<{ pending: PendingConnection | null; held: HeldNode | null }>({ pending: null, held: null });

/** Whether one of `nodes` does not belong to the node that is followed in `owner`, or not on the same side of it. */
export function apart(owner: Followed | undefined, ...nodes: NodeId[]): boolean {
  const reach = owner?.reach;
  if (!reach) return false;
  const on = (side: ReadonlySet<NodeId>) => nodes.every((node) => node === reach.node || side.has(node));
  return !on(reach.reads) && !on(reach.readBy);
}
interface Followed {
  reach?: { node: NodeId; reads: ReadonlySet<NodeId>; readBy: ReadonlySet<NodeId> } | null;
}

const OWNER = Symbol('graph');
/** The nodes drawn below this component belong to `owner`. */
export const setOwner = (owner: () => object): void => void setContext(OWNER, owner);
export const ownerOf = (): (() => object) | undefined => getContext<(() => object) | undefined>(OWNER);

export function beginConnection(node: NodeId, port: PortId, direction: PortDirection, owner: object | null = null): void {
  connection.pending = { owner, node, port, direction, candidates: null };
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

/** A node is over the graph of `owner`; `null`: over none. */
export function hold(owner: object | null, offer?: InsertionOffer): void {
  if (!owner || !offer) {
    if (connection.held) connection.held = null;
    return;
  }
  const keys = (ports: InsertionOffer['inputs']) => new Set(Object.values(ports).flatMap((refs) => (refs ?? []).map((ref) => portKey(ref.node, ref.port))));
  // Its inputs take outputs of the graph, its outputs go to inputs.
  connection.held = { owner, inputs: keys(offer.outputs), outputs: keys(offer.inputs) };
}

/** How a port should present itself during the current drag. */
export function portFeedback(node: NodeId, port: PortId, side: PortDirection, owner?: object): PortFeedback {
  const { pending, held } = connection;
  if (held && (owner === undefined || held.owner === owner)) return (side === 'input' ? held.inputs : held.outputs).has(portKey(node, port)) ? 'candidate' : 'idle';
  if (!pending || (pending.owner !== null && owner !== undefined && pending.owner !== owner)) return 'idle';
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
