import type { useSvelteFlow } from '@xyflow/svelte';
import type { FitViewOptions } from '@xyflow/svelte';
import { graph } from './graph.svelte';
type Padding = NonNullable<FitViewOptions['padding']>;
/** Moving the view on purpose, from anywhere. */
class View {
  flow: ReturnType<typeof useSvelteFlow> | null = null;
  /** What lies over the canvas on each side, so that the middle is the middle of what is seen. */
  under = { left: 0, right: 0, top: 0, bottom: 0 };
  pad(part: number): Padding {
    const box = document.querySelector('[data-testid="canvas"]')?.getBoundingClientRect();
    const free = Math.min((box?.width ?? 0) - this.under.left - this.under.right, (box?.height ?? 0) - this.under.top - this.under.bottom);
    const px = (side: number): `${number}px` => `${Math.round(side + part * free)}px`;
    return { left: px(this.under.left), right: px(this.under.right), top: px(this.under.top), bottom: px(this.under.bottom) };
  }
  #ms = () => (document.documentElement.classList.contains('still') || matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 220);
  show(id: string) {
    graph.selected = new Set([id]);
    void this.flow?.fitView({ nodes: [{ id }], duration: this.#ms(), maxZoom: 1, minZoom: 0.7, padding: this.pad(0.2) });
  }
  all = () => void this.flow?.fitView({ duration: this.#ms(), padding: this.pad(0.08), maxZoom: 1 });
  zoom = (by: number) => void (by > 1 ? this.flow?.zoomIn({ duration: this.#ms() }) : this.flow?.zoomOut({ duration: this.#ms() }));
  /** The middle of what is seen, for a node added without a pointer. */
  middle() {
    const box = document.querySelector('[data-testid="canvas"]')?.getBoundingClientRect();
    return this.flow?.screenToFlowPosition({ x: (box?.left ?? 0) + (this.under.left + (box?.width ?? 0) - this.under.right) / 2 - 80, y: (box?.top ?? 0) + (box?.height ?? 0) / 2 - 40 }) ?? { x: 0, y: 0 };
  }
}
export const view = new View();
