// What of the window is shown and how large: how this person likes it, whatever
// is open. Never part of a document and never in its layout file.
import { between, flag, list, Memory, oneOf, orNull, read, small, soon, sound, text, write } from './kept';
import { Arrangements } from './arrangements.svelte';
import { Keys } from './keys.svelte';
import { INSPECTOR, LOWER, SIDE, VIEWER, type Wishes } from './layout';

const KEY = 'openvision.window';
const VERSION = 1;
export type Theme = 'dark' | 'light';
export type Density = 'compact' | 'comfortable';

interface Window {
  side: string | null;
  lastSide: string;
  kept: string[];
  inspector: boolean;
  pinned: boolean;
  viewer: boolean;
  lower: boolean;
  sideWidth: number;
  inspectorWidth: number;
  viewerShare: number;
  splitShare: number;
  lowerHeight: number;
  appearance: Theme | 'system';
  density: Density;
  memory: Record<string, string | number | boolean>;
}
const id = text(80);
const checks = {
  side: orNull(id),
  lastSide: id,
  kept: list(id, 40),
  inspector: flag,
  pinned: flag,
  viewer: flag,
  lower: flag,
  sideWidth: between(SIDE.min, SIDE.max),
  inspectorWidth: between(INSPECTOR.min, INSPECTOR.max),
  viewerShare: between(0.1, 0.9),
  splitShare: between(0.1, 0.9),
  lowerHeight: between(LOWER.min, 4000),
  appearance: oneOf('dark', 'light', 'system'),
  density: oneOf('compact', 'comfortable'),
  memory: small,
};
export const USUAL: Window = {
  side: 'workflow',
  lastSide: 'workflow',
  kept: ['workflow', 'nodes', 'project'],
  inspector: true,
  pinned: false,
  viewer: true,
  lower: false,
  sideWidth: SIDE.usual,
  inspectorWidth: INSPECTOR.usual,
  viewerShare: VIEWER.usual,
  splitShare: 0.5,
  lowerHeight: LOWER.usual,
  appearance: 'system',
  density: 'compact',
  memory: {},
};

/** The theme was kept by itself before. */
function earlier(): Window {
  try {
    const theme = localStorage.getItem('openvision.appearance');
    return theme === 'dark' || theme === 'light' ? { ...USUAL, appearance: theme } : USUAL;
  } catch {
    return USUAL;
  }
}

export class ShellModel {
  /** The subject the panel on the left shows; `null` while it is put away. */
  side = $state<string | null>(null);
  /** The one it showed last, for when it is called back. */
  lastSide = $state('workflow');
  /** The subjects that stand in its row, in order; the others are in its list. */
  kept = $state.raw<string[]>([]);
  /** The properties may come: false while the person has put them away. */
  #inspector = $state(true);
  /** The properties stay while nothing is chosen; else they come and go with the choice. */
  pinned = $state(false);
  viewer = $state(true);
  /** Problems, results and the like, below the graph. */
  lower = $state(false);
  sideWidth = $state(SIDE.usual);
  inspectorWidth = $state(INSPECTOR.usual);
  viewerShare = $state<number>(VIEWER.usual);
  splitShare = $state(0.5);
  lowerHeight = $state(LOWER.usual);
  appearance = $state<Theme | 'system'>('system');
  /** How much room there is around things. */
  density = $state<Density>('compact');
  #latest = $state<Wishes['latest']>('inspector');
  /** The list of everything that can be done or opened (`CommandPalette`). */
  palette = $state(false);
  /** The overview map of the graph, called from the bar below it. */
  minimap = $state(false);
  /** Arrangements of the window by name, and whether their list is open. */
  readonly arrangements: Arrangements = new Arrangements(this);
  arranging = $state(false);
  /** The keys of the commands, and whether their list is open. */
  readonly keys = new Keys();
  keyList = $state(false);
  /** What parts of the window remember that belong to no document. */
  readonly memory: Memory;

  constructor() {
    const was = sound(read(KEY, VERSION), checks, earlier());
    this.side = was.side;
    this.lastSide = was.lastSide;
    this.kept = was.kept;
    this.#inspector = was.inspector;
    this.pinned = was.pinned;
    this.viewer = was.viewer;
    this.lower = was.lower;
    this.sideWidth = was.sideWidth;
    this.inspectorWidth = was.inspectorWidth;
    this.viewerShare = was.viewerShare;
    this.splitShare = was.splitShare;
    this.lowerHeight = was.lowerHeight;
    this.appearance = was.appearance;
    this.density = was.density;
    this.memory = new Memory(was.memory, () => soon(KEY, () => this.#write()));
    let before = JSON.stringify(this.#now());
    $effect.root(() => {
      $effect(() => {
        const now = JSON.stringify(this.#now());
        if (now !== before) soon(KEY, () => this.#write());
        before = now;
      });
    });
  }

  #now(): Omit<Window, 'memory'> {
    const { side, lastSide, kept, inspector, pinned, viewer, lower, sideWidth, inspectorWidth, viewerShare, splitShare, lowerHeight, appearance, density } = this;
    return { side, lastSide, kept, inspector, pinned, viewer, lower, sideWidth, inspectorWidth, viewerShare, splitShare, lowerHeight, appearance, density };
  }
  #write(): void {
    write(KEY, VERSION, { ...this.#now(), memory: this.memory.all() });
  }

  get inspector(): boolean {
    return this.#inspector;
  }
  set inspector(shown: boolean) {
    this.#inspector = shown;
    if (shown) this.#latest = 'inspector';
  }

  /**
   * Whether the properties are shown: put away by the person, never; pinned,
   * always; else while something is chosen (`chosen`, which lingers a moment
   * so that a quick change of choice does not make them go and come).
   */
  properties(chosen: boolean): boolean {
    return this.#inspector && (this.pinned || chosen);
  }

  wishes(split: boolean): Wishes {
    const { inspector, viewer, lower, sideWidth, inspectorWidth, viewerShare, splitShare, lowerHeight } = this;
    return { side: this.side !== null, inspector, viewer, lower, split, sideWidth, inspectorWidth, viewerShare, splitShare, lowerHeight, latest: this.#latest };
  }

  show(view: string): void {
    this.side = view;
    this.lastSide = view;
    this.#latest = 'side';
  }

  hideSide(): void {
    this.side = null;
  }

  callSide(): void {
    this.show(this.lastSide);
  }

  keep(view: string): void {
    this.kept = this.kept.includes(view) ? this.kept.filter((id) => id !== view) : [...this.kept, view];
  }

  /** The sizes as they are at first; what is shown stays shown. */
  usualSizes(): void {
    this.sideWidth = USUAL.sideWidth;
    this.inspectorWidth = USUAL.inspectorWidth;
    this.viewerShare = USUAL.viewerShare;
    this.splitShare = USUAL.splitShare;
    this.lowerHeight = USUAL.lowerHeight;
  }
}
