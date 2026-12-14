// What is remembered from one window to the next. There are three kinds and
// each has its own place:
//   openvision.window     how this person likes the window (every project)
//   openvision.projects   what was open in a folder
//   openvision.places     where one was in a document, by its file
// None of it is in a workflow or its layout file: it means nothing to a run and
// nothing to another person.
//
// What is read was written by another version, or is broken, or is gone. Each
// part is checked by itself; what is not what it should be is as if it had
// never been kept.

export type Check<T> = (value: unknown) => value is T;
type Checks<T> = { [K in keyof T]-?: Check<T[K]> };

export const flag: Check<boolean> = (v): v is boolean => typeof v === 'boolean';
export const text = (long = 1000): Check<string> => (v): v is string => typeof v === 'string' && v.length <= long;
export const between = (low: number, high: number): Check<number> => (v): v is number => typeof v === 'number' && v >= low && v <= high;
export const oneOf = <const T extends string>(...all: T[]): Check<T> => (v): v is T => all.includes(v as T);
export const orNull = <T>(is: Check<T>): Check<T | null> => (v): v is T | null => v === null || is(v);
export const list = <T>(is: Check<T>, most = 200): Check<T[]> => (v): v is T[] => Array.isArray(v) && v.length <= most && v.every(is);
export const shape = <T extends object>(checks: Checks<T>): Check<T> => (v): v is T => {
  if (typeof v !== 'object' || v === null) return false;
  return (Object.keys(checks) as (keyof T)[]).every((key) => checks[key]((v as T)[key]));
};
export const record = <T>(is: Check<T>, most = 200): Check<Record<string, T>> => (v): v is Record<string, T> =>
  typeof v === 'object' && v !== null && !Array.isArray(v) && Object.keys(v).length <= most && Object.values(v).every(is);

/** The parts of `value` that are what they should be, the others as in `otherwise`. */
export function sound<T extends object>(value: unknown, checks: Checks<T>, otherwise: T): T {
  if (typeof value !== 'object' || value === null) return otherwise;
  const good = { ...otherwise };
  for (const key of Object.keys(checks) as (keyof T & string)[]) {
    const part = (value as Record<string, unknown>)[key];
    if (checks[key](part)) good[key] = part;
  }
  return good;
}

interface Envelope {
  version: number;
  value: unknown;
}

/** What was kept under `key` by this version; nothing when another wrote it. */
export function read(key: string, version: number): unknown {
  try {
    const kept = JSON.parse(localStorage.getItem(key) ?? 'null') as Envelope | null;
    return kept?.version === version ? kept.value : null;
  } catch {
    return null;
  }
}

/** False when the window may not store anything: it is kept for as long as it is open. */
export function write(key: string, version: number, value: unknown): boolean {
  try {
    localStorage.setItem(key, JSON.stringify({ version, value } satisfies Envelope));
    return true;
  } catch {
    return false;
  }
}

/** Entries by name, those used last first, and no more than `most` of them. */
export class Shelf<T extends object> {
  readonly #key: string;
  readonly #version: number;
  readonly #checks: Checks<T>;
  readonly #empty: T;
  readonly #most: number;

  constructor(key: string, version: number, checks: Checks<T>, empty: T, most = 60) {
    this.#key = key;
    this.#version = version;
    this.#checks = checks;
    this.#empty = empty;
    this.#most = most;
  }

  #all(): [string, unknown][] {
    const kept = read(this.#key, this.#version);
    return Array.isArray(kept) ? kept.filter((e): e is [string, unknown] => Array.isArray(e) && typeof e[0] === 'string') : [];
  }

  names(): string[] {
    return this.#all().map(([name]) => name);
  }

  get(name: string): T | null {
    const found = this.#all().find(([other]) => other === name);
    return found ? sound(found[1], this.#checks, this.#empty) : null;
  }

  put(name: string, value: T): void {
    const others = this.#all().filter(([other]) => other !== name);
    write(this.#key, this.#version, [[name, value], ...others].slice(0, this.#most));
  }

  drop(name: string): void {
    write(
      this.#key,
      this.#version,
      this.#all().filter(([other]) => other !== name),
    );
  }
}

const waiting = new Map<string, { timer: ReturnType<typeof setTimeout>; does: () => void }>();
/** Does it a little later, once for all that comes meanwhile; `settle` does it now. */
export function soon(name: string, does: () => void, ms = 400): void {
  const before = waiting.get(name);
  if (before) clearTimeout(before.timer);
  const timer = setTimeout(() => {
    waiting.delete(name);
    does();
  }, ms);
  waiting.set(name, { timer, does });
}
export function settle(): void {
  const all = [...waiting.values()];
  waiting.clear();
  for (const { timer, does } of all) {
    clearTimeout(timer);
    does();
  }
}
globalThis.addEventListener?.('pagehide', settle);

/** Small things a part of the window remembers: what was searched, how far a list was scrolled, what was folded. */
export type Small = string | number | boolean;
export const small = record<Small>((v): v is Small => (typeof v === 'string' && v.length <= 500) || (typeof v === 'number' && Number.isFinite(v)) || typeof v === 'boolean', 300);
export class Memory {
  #all: Record<string, Small>;
  readonly #changed: () => void;

  constructor(all: Record<string, Small> = {}, changed: () => void = () => undefined) {
    this.#all = { ...all };
    this.#changed = changed;
  }
  get<T extends Small>(name: string, otherwise: T): T {
    const kept = this.#all[name];
    return typeof kept === typeof otherwise ? (kept as T) : otherwise;
  }
  set(name: string, value: Small): void {
    if (this.#all[name] === value) return;
    this.#all[name] = value;
    this.#changed();
  }
  all(): Record<string, Small> {
    return { ...this.#all };
  }
  replace(all: Record<string, Small>): void {
    this.#all = { ...all };
  }
}

/** For a place that scrolls: it stands where it stood. `use:scrolled={[memory, 'name']}` */
export function scrolled(node: HTMLElement, [memory, name]: [Memory, string]): { destroy(): void } {
  const key = `scroll:${name}`;
  const wanted = memory.get(key, 0);
  let tries = wanted > 0 ? 20 : 0;
  // What it lists may come a little later: it is as long as it has to be then.
  const back = () => {
    if (tries-- <= 0) return;
    node.scrollTop = wanted;
    if (Math.abs(node.scrollTop - wanted) > 1) requestAnimationFrame(back);
    else tries = 0;
  };
  back();
  const heard = () => {
    if (tries <= 0) memory.set(key, Math.round(node.scrollTop));
  };
  const touched = () => (tries = 0);
  node.addEventListener('scroll', heard, { passive: true });
  node.addEventListener('wheel', touched, { passive: true });
  node.addEventListener('pointerdown', touched);
  return {
    destroy() {
      tries = 0;
      node.removeEventListener('scroll', heard);
      node.removeEventListener('wheel', touched);
      node.removeEventListener('pointerdown', touched);
    },
  };
}
