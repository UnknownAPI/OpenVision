// Which item of a run value is emphasised: a result row and its overlay
// are linked through it (ADR 0059). Presentation state of this window
// only, like layers: never part of the workflow, and cleared when a run
// replaces the values so that an index never points into another run.

export interface Emphasis {
  /** The run value (`viewer/overlays.ts` `valueKey`: node path and port). */
  key: string;
  /** The list item. */
  item: number;
}

export const emphasis = $state<{ current: Emphasis | null }>({ current: null });

/** Emphasises `item` of the value `key`, or nothing again when it already is. */
export function emphasize(key: string, item: number | null): void {
  const same = emphasis.current?.key === key && emphasis.current?.item === item;
  emphasis.current = item === null || same ? null : { key, item };
}

export function clearEmphasis(): void {
  emphasis.current = null;
}
