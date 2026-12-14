// What of the window is shown: presentation of this window, never part of the
// document and never in its layout file.

const KEPT = 'openvision.views';

/** What was kept the last time; nothing when the window may not store anything. */
function stored(): string[] | null {
  try {
    const list: unknown = JSON.parse(localStorage.getItem(KEPT) ?? 'null');
    return Array.isArray(list) && list.every((id) => typeof id === 'string') ? list : null;
  } catch {
    return null;
  }
}

export class ShellModel {
  /** The subject the panel on the left shows; `null` while it is put away. */
  side = $state<string | null>('workflow');
  /** The one it showed last, for when it is called back. */
  lastSide = $state('workflow');
  /** The subjects that stand in its row, in order; the others are in its list. */
  kept = $state.raw<string[]>(stored() ?? ['workflow', 'nodes']);
  inspector = $state(true);
  viewer = $state(true);
  /** Problems, results and the like, below the graph. */
  lower = $state(false);

  show(view: string): void {
    this.side = view;
    this.lastSide = view;
  }

  hideSide(): void {
    this.side = null;
  }

  callSide(): void {
    this.side = this.lastSide;
  }

  keep(view: string): void {
    this.kept = this.kept.includes(view) ? this.kept.filter((id) => id !== view) : [...this.kept, view];
    try {
      localStorage.setItem(KEPT, JSON.stringify(this.kept));
    } catch {
      // Kept for this window only.
    }
  }
}
