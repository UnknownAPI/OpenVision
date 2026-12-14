// Arrangements of the window by name: which sheets are there and how large.
// They belong to the person and not to a document; what is open, chosen or
// looked at does not change when one is taken.
import { between, flag, orNull, Shelf, text } from './kept';
import { INSPECTOR, LOWER, SIDE, VIEWER } from './layout';
import type { ShellModel } from './shell.svelte';

export interface Arrangement {
  side: string | null;
  inspector: boolean;
  viewer: boolean;
  lower: boolean;
  sideWidth: number;
  inspectorWidth: number;
  viewerShare: number;
  splitShare: number;
  lowerHeight: number;
}
const checks = {
  side: orNull(text(80)),
  inspector: flag,
  viewer: flag,
  lower: flag,
  sideWidth: between(SIDE.min, SIDE.max),
  inspectorWidth: between(INSPECTOR.min, INSPECTOR.max),
  viewerShare: between(0.1, 0.9),
  splitShare: between(0.1, 0.9),
  lowerHeight: between(LOWER.min, 4000),
};
const usual: Arrangement = { side: 'workflow', inspector: true, viewer: true, lower: false, sideWidth: SIDE.usual, inspectorWidth: INSPECTOR.usual, viewerShare: VIEWER.usual, splitShare: 0.5, lowerHeight: LOWER.usual };

/** Those that are always there. */
export const GIVEN: readonly { name: string; what: string; as: Arrangement }[] = [
  { name: 'Usual', what: 'Side panel, graph, viewer, properties', as: usual },
  { name: 'Building', what: 'Node library, graph and properties', as: { ...usual, side: 'nodes', viewer: false } },
  { name: 'Looking', what: 'Large viewer beside the graph', as: { ...usual, side: null, viewerShare: 0.68 } },
  { name: 'Troubleshooting', what: 'Graph and viewer, with problems and results below', as: { ...usual, side: null, lower: true } },
  { name: 'Only the graph', what: 'All other panels hidden', as: { ...usual, side: null, inspector: false, viewer: false } },
];
const MOST = 20;

export class Arrangements {
  readonly #shell: ShellModel;
  readonly #shelf = new Shelf<Arrangement>('openvision.arrangements', 1, checks, usual, MOST);
  names = $state.raw<string[]>([]);
  /** How it was before one was taken. */
  before = $state.raw<Arrangement | null>(null);

  constructor(shell: ShellModel) {
    this.#shell = shell;
    this.names = this.#shelf.names();
  }

  now(): Arrangement {
    const { side, inspector, viewer, lower, sideWidth, inspectorWidth, viewerShare, splitShare, lowerHeight } = this.#shell;
    return { side, inspector, viewer, lower, sideWidth, inspectorWidth, viewerShare, splitShare, lowerHeight };
  }
  #put(as: Arrangement): void {
    const { side, ...rest } = as;
    Object.assign(this.#shell, rest);
    if (side === null) this.#shell.hideSide();
    else this.#shell.show(side);
  }

  find(name: string): Arrangement | null {
    return this.names.includes(name) ? this.#shelf.get(name) : (GIVEN.find((g) => g.name === name)?.as ?? null);
  }
  take(name: string): boolean {
    const as = this.find(name);
    if (!as) return false;
    this.before = this.now();
    this.#put(as);
    return true;
  }
  /** As it was before the last one was taken; and back again. */
  back(): void {
    const as = this.before;
    if (!as) return;
    this.before = this.now();
    this.#put(as);
  }

  /** Why it cannot be called that; null: it can. */
  wrong(name: string, but: string | null = null): string | null {
    const wanted = name.trim();
    if (wanted === '') return 'It needs a name.';
    if (wanted.length > 60) return 'That is too long.';
    if (GIVEN.some((g) => g.name.toLowerCase() === wanted.toLowerCase())) return `${wanted} is always there.`;
    if (but !== null && wanted !== but && this.names.includes(wanted)) return `${wanted} is there already.`;
    if (but === null && !this.names.includes(wanted) && this.names.length >= MOST) return `The maximum of ${MOST} is reached.`;
    return null;
  }
  /** The window as it is now, under a name; one of that name is replaced. */
  save(name: string): boolean {
    if (this.wrong(name) !== null) return false;
    this.#shelf.put(name.trim(), this.now());
    this.names = this.#shelf.names();
    return true;
  }
  rename(from: string, to: string): boolean {
    const as = this.#shelf.get(from);
    if (!as || this.wrong(to, from) !== null) return false;
    this.#shelf.drop(from);
    this.#shelf.put(to.trim(), as);
    this.names = this.#shelf.names();
    return true;
  }
  remove(name: string): void {
    this.#shelf.drop(name);
    this.names = this.#shelf.names();
  }
}
