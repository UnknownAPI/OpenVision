import type { Literal } from '$lib/bindings/Literal';
import type { TypeId } from '$lib/bindings/TypeId';
import type { ValueSummary } from '$lib/bindings/ValueSummary';

/** Formats nanoseconds with a unit suited to the magnitude. */
export function formatDuration(ns: number): string {
  if (ns < 1_000) return `${ns} ns`;
  if (ns < 1_000_000) return `${(ns / 1_000).toFixed(1)} µs`;
  if (ns < 1_000_000_000) return `${(ns / 1_000_000).toFixed(2)} ms`;
  return `${(ns / 1_000_000_000).toFixed(2)} s`;
}

export function formatLiteral(literal: Literal): string {
  return typeof literal === 'string' ? JSON.stringify(literal) : String(literal);
}

/** A short rendering of a runtime value for tables and node rows. */
export function formatValue(value: ValueSummary | null | undefined): string {
  if (value === null || value === undefined) return '—';
  if (typeof value === 'object') {
    if ('width' in value) return `image ${value.width}×${value.height} ${value.format}`;
    return value.display;
  }
  if (typeof value === 'number' && !Number.isInteger(value)) {
    return String(Number(value.toPrecision(8)));
  }
  return formatLiteral(value);
}

/** The last dot-separated segment: `core.float` -> `float`. */
export function shortType(type: TypeId): string {
  const dot = type.lastIndexOf('.');
  return dot === -1 ? type : type.slice(dot + 1);
}

/**
 * A stable colour for a data type, derived from its identifier so that
 * extension-defined types get a colour without any frontend change.
 */
export function typeColor(type: TypeId): string {
  let hash = 0;
  for (let i = 0; i < type.length; i++) hash = (hash * 31 + type.charCodeAt(i)) >>> 0;
  return `oklch(0.7 0.14 ${hash % 360})`;
}

export function fileName(path: string | null): string {
  if (!path) return 'Untitled';
  const parts = path.split(/[\\/]/);
  return parts[parts.length - 1] || path;
}

/**
 * Parses text typed by the user into a literal for a port of the given
 * type. Returns `undefined` when the text is not a valid value. Only the
 * core scalar types can be typed in; other types must be connected.
 */
export function parseLiteral(text: string, type: TypeId): Literal | undefined {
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

/** Whether constants of a type can be entered in the editor. */
export function isLiteralType(type: TypeId): boolean {
  return type === 'core.string' || type === 'core.bool' || type === 'core.int' || type === 'core.float';
}
