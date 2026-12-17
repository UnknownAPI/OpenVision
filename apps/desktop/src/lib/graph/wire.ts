// A connection that was let go of where it cannot end: what would help there.
// The backend says what fits; here it becomes a list to choose from, and each
// choice one change.
import type { Conversion } from '$lib/bindings/Conversion';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { NodeDefinition } from '$lib/bindings/NodeDefinition';
import type { PortDirection } from '$lib/bindings/PortDirection';
import type { PortRef } from '$lib/bindings/PortRef';
import type { Type } from '$lib/bindings/Type';
import type { WireEnd } from '$lib/bindings/WireEnd';
import type { AppModel } from '$lib/state/app.svelte';
import { WIDTH, spotsOf, type Surface } from './carry.svelte';
import { connection } from './connection.svelte';
import { addCommand } from './item';
import { freePlace, type P } from './propose';

/** The header of a node and one line of a port, as `GenericNode` draws them. */
const [TOP, LINE] = [44, 20];

export interface Open {
  from: PortRef;
  direction: PortDirection;
  /** Where it was let go of, on the canvas. */
  at: P;
  /** The port it was let go of at, when it does not fit there. */
  to: PortRef | null;
  /** The node it was let go of over, and its ports that would take it. */
  ports: PortRef[];
}
export interface Choice {
  id: string;
  name: string;
  also: string;
  /** Beside the name: its kind. */
  hint: string;
  about: string;
  type: Type | null;
  run: () => Promise<boolean>;
}

const connect = (a: PortRef, b: PortRef): EditCommand => ({ op: 'connect', from_node: a.node, from_port: a.port, to_node: b.node, to_port: b.port });
const high = (d: NodeDefinition) => TOP + LINE * (d.inputs.length + d.outputs.length) + 8;
const portOf = (d: NodeDefinition, id: string, side: 'in' | 'out') => {
  const ports = side === 'in' ? d.inputs : d.outputs;
  const index = Math.max(0, ports.findIndex((p) => p.id === id));
  return { port: ports[index], y: TOP + LINE * (index + (side === 'in' ? 0 : d.inputs.length)) + LINE / 2 };
};

/** The ends in the order of data, whichever was drawn first. */
export const inOrder = ({ from, direction }: Pick<Open, 'from' | 'direction'>, other: PortRef): [PortRef, PortRef] => (direction === 'output' ? [from, other] : [other, from]);

/**
 * What a connection that ended nowhere asks for; null when it needs no answer:
 * it has one, or it never left its port.
 */
export function letGo(model: AppModel, { flow, element }: Surface, hand: P, start: P, over: PortRef | null, side: PortDirection | null): Open | null {
  const pending = connection.pending;
  if (!pending || Math.hypot(hand.x - start.x, hand.y - start.y) < 24) return null;
  const box = element.getBoundingClientRect();
  if (hand.x < box.left || hand.x > box.right || hand.y < box.top || hand.y > box.bottom) return null;
  const { node, port, direction, candidates } = pending;
  const open: Open = { from: { node, port }, direction, at: flow.screenToFlowPosition(hand), to: null, ports: [] };
  // Output to output: there is nothing between them.
  if (over) return side === direction || over.node === node ? null : { ...open, to: over };
  const under = document.elementFromPoint?.(hand.x, hand.y)?.closest('.svelte-flow__node')?.getAttribute('data-id') ?? null;
  if (under === null) return open;
  if (under === node || !candidates) return null;
  const known = model.graph.nodes.find((n) => n.id === under)?.data;
  const ports = (direction === 'output' ? known?.inputs : known?.outputs)?.filter((p) => candidates.has(`${under}:${p.id}`)).map((p) => ({ node: under, port: p.id })) ?? [];
  return ports.length > 0 ? { ...open, ports } : null;
}

/** The one port of the node under the hand that can be meant: the only one, or the only one without a value. */
export function onlyOne(model: AppModel, open: Open): PortRef | null {
  if (open.ports.length === 1) return open.ports[0]!;
  const node = model.graph.nodes.find((n) => n.id === open.ports[0]?.node)?.data;
  const free = open.ports.filter((p) => node?.inputs.find((i) => i.id === p.port)?.kind === 'unbound');
  return free.length === 1 ? free[0]! : null;
}

export async function choices(model: AppModel, surface: Surface, open: Open): Promise<Choice[]> {
  const { backend } = model;
  if (open.ports.length > 0) {
    const node = model.graph.nodes.find((n) => n.id === open.ports[0]!.node)?.data;
    return open.ports.map((port) => {
      const known = [...(node?.inputs ?? []), ...(node?.outputs ?? [])].find((p) => p.id === port.port);
      return { id: port.port, name: known?.name ?? port.port, also: '', hint: known?.typeText ?? '', about: known?.description ?? '', type: known?.type ?? null, run: () => model.edit(connect(...inOrder(open, port))) };
    });
  }
  const named = (type: string) => model.definitions.get(type)?.definition;
  if (open.to) {
    const [from, to] = inOrder(open, open.to);
    const found = await backend.conversions(model.scope, from, to);
    return found.flatMap((way) => {
      const definition = named(way.node_type);
      return definition ? [{ id: definition.id, name: definition.display_name, also: `${definition.id} ${definition.category ?? ''}`, hint: definition.category ?? '', about: definition.description ?? '', type: portOf(definition, way.output, 'out').port?.type ?? null, run: () => between(model, surface, definition, way, from, to) }] : [];
    });
  }
  const found = await backend.wireEnds(model.scope, open.from.node, open.from.port, open.direction);
  return found.flatMap((end) => {
    const definition = named(end.node_type);
    if (!definition) return [];
    const { port } = portOf(definition, end.port, open.direction === 'output' ? 'in' : 'out');
    return [{ id: definition.id, name: definition.display_name, also: `${definition.id} ${definition.category ?? ''}`, hint: definition.category ?? '', about: definition.description ?? '', type: port?.type ?? null, run: () => atEnd(model, surface, definition, end, open) }];
  });
}

/** Whether `to` is read by `from` already: a connection back would go round in a circle. */
export async function circle(model: AppModel, open: Open): Promise<boolean> {
  if (!open.to) return false;
  const [from, to] = inOrder(open, open.to);
  return (await model.backend.reach(model.scope, to.node)).read_by.includes(from.node);
}

/** Adds the node with its port where the connection ended. */
async function atEnd(model: AppModel, { flow }: Surface, definition: NodeDefinition, end: WireEnd, open: Open): Promise<boolean> {
  const { y } = portOf(definition, end.port, open.direction === 'output' ? 'in' : 'out');
  const at = freePlace({ x: open.at.x - (open.direction === 'output' ? 0 : WIDTH), y: open.at.y - y }, { w: WIDTH, h: high(definition) }, spotsOf(model, flow));
  return put(model, definition, at, (node) => [connect(...inOrder(open, { node, port: end.port }))]);
}

/** Adds the node between the two, in their middle. */
async function between(model: AppModel, { flow }: Surface, definition: NodeDefinition, way: Conversion, from: PortRef, to: PortRef): Promise<boolean> {
  const spots = spotsOf(model, flow);
  const [a, b] = [from.node, to.node].map((id) => spots.find((n) => n.id === id));
  const size = { w: WIDTH, h: high(definition) };
  const middle = a && b ? { x: (a.x + a.w + b.x - size.w) / 2, y: (a.y + a.h / 2 + b.y + b.h / 2 - size.h) / 2 } : { x: 0, y: 0 };
  return put(model, definition, freePlace(middle, size, spots), (node) => [connect(from, { node, port: way.input }), connect({ node, port: way.output }, to)]);
}

async function put(model: AppModel, definition: NodeDefinition, at: P, links: (node: string) => EditCommand[]): Promise<boolean> {
  const item = { kind: 'node', id: definition.id, name: definition.display_name, definition } as const;
  let node: string | null = null;
  if (!(await model.attempt(async () => void (node = (await model.backend.insertionOffer(model.scoped(addCommand(item)))).node))) || node === null) return false;
  const added = await model.place([addCommand(item, node, at), ...links(node)], node);
  if (added) model.bench.library.used(definition.id);
  return added;
}
