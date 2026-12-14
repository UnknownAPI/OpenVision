// A value a node gave, as something to carry: to a property that takes values
// of its type, to a viewer, to what is watched. It is named by its node and
// port; the hand holds no picture and no data.
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Literal } from '$lib/bindings/Literal';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { Type } from '$lib/bindings/Type';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import type { AppModel } from '$lib/state/app.svelte';
import { isSerializable, typesEqual } from '$lib/types';
import { carry, type At, type Place } from './carry.svelte';
import type { Assumption } from '$lib/bindings/Assumption';
import type { ShapeValue } from '$lib/bindings/ShapeValue';
import { portKey } from './connection.svelte';
import { asking, type Form, possible } from './forms.svelte';
import type { Item } from './item';

export interface Given {
  model: AppModel;
  scope: SubgraphId | null;
  node: string;
  port: string;
  type: Type | null;
  value: ValueSummary | null;
  /** Where the run has it: `node` or inside calls `call/0/node`; null: not in the run shown. */
  path: string | null;
  image: boolean;
  /** Inputs of the graph a connection from it may go to, as the backend says. */
  fits: Promise<ReadonlySet<string>>;
}

export function resultOf(model: AppModel, of: Omit<Given, 'model' | 'scope' | 'fits'>): Item {
  const { scope } = model;
  const fits = model.backend.connectionCandidates(scope, of.node, of.port, 'output').then(
    (all) => new Set(all.map((ref) => portKey(ref.node, ref.port))),
    () => new Set<string>(),
  );
  return { kind: 'value', id: `${of.node}.${of.port}`, name: `${of.node}.${of.port}`, definition: null, value: { ...of, model, scope, fits } };
}

/**
 * The value as it would be written down as a constant; `undefined`: it cannot
 * be, or not all of it is here.
 */
export function literalOf(value: ValueSummary | null): Literal | undefined {
  if (value === null) return undefined;
  if (typeof value !== 'object') return value;
  if (!('kind' in value)) return undefined;
  if (value.kind === 'enum') return value.variant;
  if (value.kind === 'quantity') return value.value;
  if (value.kind === 'optional') return value.value === null ? null : literalOf(value.value);
  if (value.kind === 'list') {
    const items = value.items.map(literalOf);
    return items.length === value.len && !items.includes(undefined) ? (items as Literal[]) : undefined;
  }
  const fields = value.fields.map((f) => [f.name, literalOf(f.value)] as const);
  return fields.some(([, v]) => v === undefined) ? undefined : (Object.fromEntries(fields) as Literal);
}

/** The frame a shape written down says it is in: the first one named. */
function frameIn(value: Literal): string | null {
  if (value === null || typeof value !== 'object') return null;
  if (!Array.isArray(value) && typeof value.frame === 'string') return value.frame;
  for (const part of Object.values(value)) {
    const found = frameIn(part as Literal);
    if (found !== null) return found;
  }
  return null;
}

/** What a property does with a value: reads it from its node, or with Ctrl writes it down as it is now. */
export function propertyPlace(model: AppModel, node: string, port: { id: string; name: string; type: Type | null }, done: (command: EditCommand) => Promise<boolean>): Pick<Place, 'does' | 'take'> {
  const way = (item: Item, at: At): { says: string; command: EditCommand } | null => {
    const given = item.value;
    if (!given || given.model !== model || given.scope !== model.scope || given.node === node) return null;
    const known = carry.known;
    const literal = port.type !== null && given.type !== null && typesEqual(given.type, port.type) && isSerializable(port.type, model.types) ? literalOf(given.value) : undefined;
    const fits = known?.has(portKey(node, port.id)) ?? false;
    if (literal !== undefined && (at.copy || !fits)) return { says: `${port.name} is set to a copy of the current value`, command: { op: 'set_binding', node, port: port.id, binding: { const: literal } } };
    if (!fits) return null;
    return { says: `${port.name} reads ${item.name} in every run${literal === undefined ? '' : '. Ctrl: a copy of what it is now'}`, command: { op: 'connect', from_node: given.node, from_port: given.port, to_node: node, to_port: port.id } };
  };
  // A shape of a picture: the backend says what it is on those the node reads.
  const onto = ({ form, value }: { form: Form; value: ShapeValue }) => (assume: Assumption | null) => model.backend.placeShape(model.scope, node, port.id, value, form.picture, assume);
  const shaped = ({ form }: Item) => {
    const value = form?.as(port.type) ?? null;
    return form && value ? { form, value } : null;
  };
  const says = (item: Item, { form, value }: { form: Form; value: ShapeValue }): string | null => {
    const known = form.on(JSON.stringify([model.documentEpoch, model.scope, node, port.id, value]), model.run, onto({ form, value }));
    if (!possible(known)) return null;
    const what = `${port.name} becomes ${item.name}`;
    if (known === undefined) return what;
    if (known.shape === null) return `${what}. From another image: you choose how coordinates are mapped`;
    return `${what}, in the frame “${frameIn(known.shape.value) ?? form.picture.frame}”${known.moved ? ', at the corresponding position on the part' : ''}`;
  };
  return {
    does: (item, at) => {
      const shape = shaped(item);
      return shape ? says(item, shape) : (way(item, at)?.says ?? null);
    },
    take: async (item, at) => {
      const shape = shaped(item);
      if (shape) {
        const settled = await asking.settle(item, port.name, onto(shape));
        const made = settled?.carry.shape;
        if (!made) return false;
        if (!port.type || !typesEqual(made.type, port.type)) {
          await asking.tell(item, port.name, 'The shape would be rotated or distorted on this image, which the property cannot represent');
          return false;
        }
        return done({ op: 'set_binding', node, port: port.id, binding: { const: made.value } });
      }
      const found = way(item, at);
      return found !== null && done(found.command);
    },
  };
}
