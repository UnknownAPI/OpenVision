import type { Literal } from '$lib/bindings/Literal';
import type { TensorSummary } from '$lib/bindings/TensorSummary';
import type { Type } from '$lib/bindings/Type';
import type { ValueSummary } from '$lib/bindings/ValueSummary';
import { formatType, typeArgs, typeHead, type TypeMap } from '$lib/types';

export { typeColor } from '$lib/types';

/** Formats nanoseconds with a unit suited to the magnitude. */
export function formatDuration(ns: number): string {
  if (ns < 1_000) return `${ns} ns`;
  if (ns < 1_000_000) return `${(ns / 1_000).toFixed(1)} µs`;
  if (ns < 1_000_000_000) return `${(ns / 1_000_000).toFixed(2)} ms`;
  return `${(ns / 1_000_000_000).toFixed(2)} s`;
}

/** A constant as compact JSON, which is how it is stored. */
/** A size in memory: 12.6 MB. */
export function formatBytes(bytes: number): string {
  const units = ['B', 'kB', 'MB', 'GB'];
  let [value, at] = [bytes, 0];
  while (value >= 1000 && at < units.length - 1) [value, at] = [value / 1000, at + 1];
  return `${at === 0 || value >= 100 ? Math.round(value) : Number(value.toPrecision(3))} ${units[at]}`;
}

/** A constant in words: `x 4, y 3`; what is made of others in parentheses. Numbers are exact. */
export function formatLiteral(literal: Literal): string {
  if (literal === null || typeof literal !== 'object') return typeof literal === 'string' ? JSON.stringify(literal) : String(literal);
  if (Array.isArray(literal)) return `[${literal.map(formatLiteral).join(', ')}]`;
  const part = (value: Literal) => (value !== null && typeof value === 'object' && !Array.isArray(value) ? `(${formatLiteral(value)})` : formatLiteral(value));
  return Object.entries(literal)
    .filter((e): e is [string, Literal] => e[1] !== undefined && e[1] !== null)
    // What is measured first, what it is called after it.
    .sort((a, b) => Number(typeof a[1] === 'string') - Number(typeof b[1] === 'string'))
    .map(([name, value]) => `${name} ${part(value)}`)
    .join(', ');
}

function formatNumber(value: number): string {
  return Number.isInteger(value) ? String(value) : String(Number(value.toPrecision(8)));
}

/**
 * A short, single-line rendering of a runtime value for tables and node
 * rows. With the catalog's types, enum variants show their label.
 */
export function formatValue(value: ValueSummary | null | undefined, types?: TypeMap): string {
  if (value === null || value === undefined) return '—';
  if (typeof value === 'number') return formatNumber(value);
  if (typeof value !== 'object') return formatLiteral(value);
  if ('kind' in value) {
    switch (value.kind) {
      case 'enum': {
        const head = typeHead(value.type);
        const definition = head === null ? undefined : types?.get(head);
        const variants = definition?.kind === 'enum' ? definition.variants : [];
        return variants.find((variant) => variant.id === value.variant)?.display_name ?? value.variant;
      }
      case 'list': {
        const shown = value.items.slice(0, 4).map((item) => formatValue(item, types));
        const more = value.len > shown.length ? `, … ${value.len} items` : '';
        return `[${shown.join(', ')}${more}]`;
      }
      case 'optional':
        return value.value === null ? 'none' : formatValue(value.value, types);
      case 'struct':
        return `{${value.fields.map((field) => `${field.name}: ${formatValue(field.value, types)}`).join(', ')}}`;
      case 'quantity':
        return `${formatNumber(value.value)} ${value.symbol}`;
    }
  }
  if ('width' in value) {
    const origin = value.origin_x !== 0 || value.origin_y !== 0 ? ` at (${formatNumber(value.origin_x)}, ${formatNumber(value.origin_y)})` : '';
    return `image ${value.width}×${value.height} ${value.format} in ${value.frame}${origin}`;
  }
  if ('element' in value) return formatTensor(value);
  return value.display;
}

/**
 * A tensor's summary on one line: element type, shape, where it lives and
 * a short preview. Elements are never all transferred (ADR 0046).
 */
export function formatTensor(value: TensorSummary): string {
  const device = value.device ? ` on ${value.device}` : '';
  const frame = value.frame ? ` in ${value.frame}` : '';
  const count = value.shape.reduce((n, d) => n * d, 1);
  const preview = value.preview.length === 0 ? '' : ` [${value.preview.map((v) => (v === null ? 'NaN' : formatNumber(v))).join(', ')}${count > value.preview.length ? ', …' : ''}]`;
  return `tensor ${value.element} [${value.shape.join(', ')}]${device}${frame}${preview}`;
}

/**
 * A constant as shown on a node row: like `formatLiteral`, except that an
 * enum variant is shown by the label its type definition gives it.
 */
export function formatConstant(literal: Literal, type: Type | null, types?: TypeMap): string {
  const head = type === null ? null : typeHead(type);
  const definition = head === null ? undefined : types?.get(head);
  if (typeof literal === 'string' && definition?.kind === 'enum') {
    return definition.variants.find((variant) => variant.id === literal)?.display_name ?? literal;
  }
  if (definition?.kind === 'quantity') {
    const quantity = quantityLiteral(literal);
    if (quantity) {
      const symbol = definition.units.find((unit) => unit.id === quantity.unit)?.symbol ?? quantity.unit;
      return `${formatNumber(quantity.value)} ${symbol}`;
    }
  }
  return formatLiteral(literal);
}

/** The parts of a quantity constant, `{"value": 2.5, "unit": "mm"}`; null if it has another shape. */
export function quantityLiteral(literal: Literal | null): { value: number; unit: string } | null {
  if (literal === null || typeof literal !== 'object' || Array.isArray(literal)) return null;
  const { value, unit } = literal;
  return typeof value === 'number' && typeof unit === 'string' ? { value, unit } : null;
}

/** Identifier-based short name: `core.float` -> `float`, `core.list<core.float>` -> `list<float>`. */
export function shortType(type: Type): string {
  if (typeof type === 'object' && 'var' in type) return type.var;
  const head = typeHead(type)!;
  const dot = head.lastIndexOf('.');
  const name = dot === -1 ? head : head.slice(dot + 1);
  const args = typeArgs(type);
  return args.length === 0 ? name : `${name}<${args.map(shortType).join(', ')}>`;
}

/** The display name where the catalog is at hand, the short identifier otherwise. */
export function typeLabel(type: Type | null, types?: TypeMap): string {
  if (type === null) return 'unknown';
  return types ? formatType(type, types) : shortType(type);
}

export function fileName(path: string | null): string {
  if (!path) return 'Untitled';
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/**
 * Parses text typed by the user into a scalar constant. Returns `undefined`
 * when the text is not a valid value of the scalar type. Constants of every
 * other type are built by the structured editors, not parsed from text.
 */
export function parseLiteral(text: string, type: Type): Literal | undefined {
  switch (type) {
    case 'core.string':
      return text;
    case 'core.bool':
      return text === 'true' ? true : text === 'false' ? false : undefined;
    case 'core.int': {
      if (!/^[+-]?\d+$/.test(text.trim())) return undefined;
      const value = Number(text);
      return Number.isSafeInteger(value) ? value : undefined;
    }
    case 'core.float': {
      if (text.trim() === '') return undefined;
      const value = Number(text);
      return Number.isFinite(value) ? value : undefined;
    }
    default:
      return undefined;
  }
}

/** Whether a type is one of the scalars that are typed in as text. */
export function isLiteralType(type: Type): boolean {
  return type === 'core.string' || type === 'core.bool' || type === 'core.int' || type === 'core.float';
}

/**
 * The status bar's frame of an image: `frame board`, and with an origin
 * `frame board at (−500, −380)` (showcase D5: the space before `at` was lost).
 */
export function frameText(info: { frame: string; origin_x: number; origin_y: number }): string {
  const origin = info.origin_x !== 0 || info.origin_y !== 0 ? ` at (${formatNumber(info.origin_x)}, ${formatNumber(info.origin_y)})` : '';
  return `frame ${info.frame}${origin}`;
}
