// Structural sharing. The backend answers every change with the whole state
// of the document; most of it is what it was. `share` gives the new value with
// every part that did not change being the very object shown before, so that
// what is drawn from such a part is not drawn again.

const plain = (value: object) => {
  const prototype = Object.getPrototypeOf(value) as unknown;
  return prototype === Object.prototype || prototype === null;
};

const identified = (value: unknown): value is { id: string } =>
  typeof value === 'object' && value !== null && typeof (value as { id?: unknown }).id === 'string';

function shareArray(before: readonly unknown[], after: readonly unknown[]): readonly unknown[] {
  // Things with an identifier are followed when others come and go before them.
  let byId: Map<string, unknown> | null = null;
  if (before.length !== after.length && identified(after[0])) {
    byId = new Map();
    for (const item of before) if (identified(item)) byId.set(item.id, item);
  }
  let same = before.length === after.length;
  const shared = after.map((item, i) => {
    const old = byId ? (identified(item) ? byId.get(item.id) : undefined) : before[i];
    const kept = share(old, item);
    if (kept !== before[i]) same = false;
    return kept;
  });
  return same ? before : shared;
}

/** `after`, with the parts of `before` that are equal to its own. Changes neither. */
export function share<T>(before: unknown, after: T): T {
  if (Object.is(before, after)) return after;
  if (typeof before !== 'object' || typeof after !== 'object' || before === null || after === null) return after;
  if (Array.isArray(after)) return (Array.isArray(before) ? shareArray(before, after) : after) as T;
  if (Array.isArray(before) || !plain(before) || !plain(after)) return after;
  const old = before as Record<string, unknown>;
  const next = after as Record<string, unknown>;
  const keys = Object.keys(next);
  const oldKeys = Object.keys(old);
  // The order of the keys is the order things are drawn in: it counts.
  let same = keys.length === oldKeys.length;
  const shared: Record<string, unknown> = {};
  for (let i = 0; i < keys.length; i++) {
    const key = keys[i]!;
    const kept = share(Object.hasOwn(old, key) ? old[key] : undefined, next[key]);
    // A file may name anything, also what would be taken for the prototype.
    if (key === '__proto__') Object.defineProperty(shared, key, { value: kept, enumerable: true, configurable: true, writable: true });
    else shared[key] = kept;
    if (same && (key !== oldKeys[i] || !Object.is(kept, old[key]))) same = false;
  }
  return (same ? before : shared) as T;
}
