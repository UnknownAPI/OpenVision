// Presentation helpers for backend type expressions.
//
// Nothing here decides whether two types are compatible or what a generic
// node resolves to: the backend does that and reports the result. These
// functions only read type *definitions* from the catalog to name, colour
// and edit values.

import type { Literal } from '$lib/bindings/Literal';
import type { Type } from '$lib/bindings/Type';
import type { TypeDefinition } from '$lib/bindings/TypeDefinition';
import type { TypeId } from '$lib/bindings/TypeId';

export type TypeMap = ReadonlyMap<TypeId, TypeDefinition>;

/** What a type looks like to a generic editor or inspector. */
export type Shape = TypeDefinition['kind'] | 'variable' | 'unknown';

export function isVariable(type: Type): type is { var: string } {
  return typeof type === 'object' && 'var' in type;
}

/** The identifier of the definition a type refers to; null for a variable. */
export function typeHead(type: Type): TypeId | null {
  if (typeof type === 'string') return type;
  return 'var' in type ? null : type.type;
}

export function typeArgs(type: Type): Type[] {
  return typeof type === 'object' && 'args' in type ? type.args : [];
}

export function applyType(ctor: TypeId, args: Type[]): Type {
  return args.length === 0 ? ctor : { type: ctor, args };
}

export function typesEqual(a: Type, b: Type): boolean {
  if (typeof a === 'string' || typeof b === 'string') return a === b;
  if ('var' in a || 'var' in b) return 'var' in a && 'var' in b && a.var === b.var;
  return (
    a.type === b.type &&
    a.args.length === b.args.length &&
    a.args.every((arg, index) => typesEqual(arg, b.args[index]!))
  );
}

export function isConcrete(type: Type): boolean {
  if (typeof type === 'string') return true;
  if ('var' in type) return false;
  return type.args.every(isConcrete);
}

export function definitionOf(type: Type, types: TypeMap): TypeDefinition | undefined {
  const head = typeHead(type);
  return head === null ? undefined : types.get(head);
}

export function shapeOf(type: Type, types: TypeMap): Shape {
  if (isVariable(type)) return 'variable';
  return definitionOf(type, types)?.kind ?? 'unknown';
}

/**
 * A readable type name built from display names: `List<Optional<Float>>`.
 * Unregistered types keep their identifier; variables are upper-cased.
 */
export function formatType(type: Type | null, types: TypeMap): string {
  if (type === null) return 'unknown';
  if (isVariable(type)) return type.var.toUpperCase();
  const head = typeHead(type)!;
  const name = types.get(head)?.display_name ?? head;
  const args = typeArgs(type);
  return args.length === 0 ? name : `${name}<${args.map((arg) => formatType(arg, types)).join(', ')}>`;
}

/** The identifier form used by the backend in messages: `core.list<core.float>`. */
export function typeIdText(type: Type | null): string {
  if (type === null) return 'unknown';
  if (isVariable(type)) return type.var;
  const head = typeHead(type)!;
  const args = typeArgs(type);
  return args.length === 0 ? head : `${head}<${args.map(typeIdText).join(', ')}>`;
}

/**
 * A stable colour for a type, derived from its identifier so that
 * extension-defined types get a colour without any frontend change. A
 * container takes the colour of its element; a variable is neutral.
 */
export function typeColor(type: Type | null, types?: TypeMap): string {
  if (type === null) return 'var(--destructive)';
  if (isVariable(type)) return 'var(--muted-foreground)';
  const shape = types ? shapeOf(type, types) : 'unknown';
  const inner = typeArgs(type)[0];
  if ((shape === 'list' || shape === 'optional') && inner) return typeColor(inner, types);
  const head = typeHead(type)!;
  let hash = 0;
  for (let i = 0; i < head.length; i++) hash = (hash * 31 + head.charCodeAt(i)) >>> 0;
  return `oklch(0.7 0.14 ${hash % 360})`;
}

/** Whether constants of the type can be written in a workflow. */
export function isSerializable(type: Type, types: TypeMap): boolean {
  const definition = definitionOf(type, types);
  if (!definition) return false;
  switch (definition.kind) {
    case 'list':
    case 'optional': {
      const inner = typeArgs(type)[0];
      return inner !== undefined && isSerializable(inner, types);
    }
    default:
      return definition.capabilities.serializable;
  }
}

/**
 * The constant a new editor starts with: false, 0, the empty string, an
 * enum's default variant, the empty list, an absent optional, a structure
 * of its fields' defaults. Undefined when the type has no constants.
 */
export function initialLiteral(type: Type, types: TypeMap): Literal | undefined {
  const definition = definitionOf(type, types);
  if (!definition) return undefined;
  switch (definition.kind) {
    case 'scalar':
      return definition.repr === 'bool' ? false : definition.repr === 'string' ? '' : 0;
    case 'enum':
      return definition.default;
    case 'list':
      return [];
    case 'optional':
      return null;
    case 'struct': {
      const value: { [key: string]: Literal } = {};
      for (const field of definition.fields) {
        const initial = field.default ?? initialLiteral(field.type, types);
        if (initial === undefined) return undefined;
        value[field.id] = initial;
      }
      return value;
    }
    case 'quantity':
      // Constants always carry their unit: a new one starts in the base unit.
      return { value: 0, unit: definition.base_unit };
    case 'opaque':
      return undefined;
  }
}

/** Every registered type that takes no arguments, sorted by display name. */
export function plainTypes(types: TypeMap): TypeDefinition[] {
  return [...types.values()].sort((a, b) => a.display_name.localeCompare(b.display_name));
}
