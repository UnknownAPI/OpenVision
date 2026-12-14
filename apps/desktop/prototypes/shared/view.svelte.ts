import type { useSvelteFlow } from '@xyflow/svelte';
import { graph } from './graph.svelte';
/** Moving the view on purpose, from anywhere. */
class View {
  flow: ReturnType<typeof useSvelteFlow> | null = null;
  #ms = () => (document.documentElement.classList.contains('still') || matchMedia('(prefers-reduced-motion: reduce)').matches ? 0 : 220);
  show(id: string) {
    graph.selected = new Set([id]);
    void this.flow?.fitView({ nodes: [{ id }], duration: this.#ms(), maxZoom: 1, minZoom: 0.7, padding: 0.4 });
  }
  all = () => void this.flow?.fitView({ duration: this.#ms(), padding: 0.08, maxZoom: 1 });
  zoom = (by: number) => void (by > 1 ? this.flow?.zoomIn({ duration: this.#ms() }) : this.flow?.zoomOut({ duration: this.#ms() }));
  /** The middle of what is seen, for a node added without a pointer. */
  middle() {
    const box = document.querySelector('[data-testid="canvas"]')?.getBoundingClientRect();
    return this.flow?.screenToFlowPosition({ x: (box?.left ?? 0) + (box?.width ?? 0) / 2 - 80, y: (box?.top ?? 0) + (box?.height ?? 0) / 2 - 40 }) ?? { x: 0, y: 0 };
  }
}
export const view = new View();
