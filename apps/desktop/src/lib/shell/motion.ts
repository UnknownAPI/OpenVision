// How a sheet comes and goes: a short way and out of sight. It can be turned
// round at any moment, and nothing under a hand ever moves like this.
import { cubicOut } from 'svelte/easing';
import type { TransitionConfig } from 'svelte/transition';

const MS = 160;
/** The person asked for less movement, or there is nothing that could move. */
export const still = (): boolean => typeof Element.prototype.animate !== 'function' || (globalThis.matchMedia?.('(prefers-reduced-motion: reduce)').matches ?? false);

/** How long a movement of the view takes: none for one who asked for less. */
export const glide = (ms: number): number => (still() ? 0 : ms);

export function sheet(_node: Element, { x = 0, y = 0 }: { x?: number; y?: number }): TransitionConfig {
  if (still()) return { duration: 0 };
  return { duration: MS, easing: cubicOut, css: (t, u) => `translate: ${x * u}px ${y * u}px; opacity: ${t}` };
}
