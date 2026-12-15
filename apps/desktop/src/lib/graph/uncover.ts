// How far the graph moves when a panel that came covers what is chosen: just
// far enough on the side that was taken, as far as the other edge allows, and
// never back. Pure, so that every edge of the view can be tested.

export interface Rect {
  left: number;
  top: number;
  right: number;
  bottom: number;
}
interface Side {
  left: number;
  top: number;
  right: number;
  bottom: number;
  width: number;
  height: number;
}

/** What is chosen, in pixels of the canvas, from flow positions and sizes. */
export function chosenBox(nodes: { position: { x: number; y: number }; measured?: { width?: number; height?: number } }[], viewport: { x: number; y: number; zoom: number }): Rect {
  const at = (v: number, o: number) => o + v * viewport.zoom;
  return {
    left: Math.min(...nodes.map((n) => at(n.position.x, viewport.x))),
    top: Math.min(...nodes.map((n) => at(n.position.y, viewport.y))),
    right: Math.max(...nodes.map((n) => at(n.position.x + (n.measured?.width ?? 200), viewport.x))),
    bottom: Math.max(...nodes.map((n) => at(n.position.y + (n.measured?.height ?? 80), viewport.y))),
  };
}

/** The shift of the viewport (canvas pixels) for `box` after the canvas went from `before` to `now`. */
export function uncoverShift(box: Rect, before: Side, now: Side, margin = 24): { dx: number; dy: number } {
  let dx = 0;
  let dy = 0;
  const pos = (v: number) => Math.max(0, v);
  if (now.right < before.right - 0.5) dx = -Math.min(pos(box.right - (now.width - margin)), pos(box.left - margin));
  else if (now.left > before.left + 0.5) dx = Math.min(pos(margin - box.left), pos(now.width - margin - box.right));
  if (now.bottom < before.bottom - 0.5) dy = -Math.min(pos(box.bottom - (now.height - margin)), pos(box.top - margin));
  else if (now.top > before.top + 0.5) dy = Math.min(pos(margin - box.top), pos(now.height - margin - box.bottom));
  return { dx: Math.abs(dx) > 0.5 ? dx : 0, dy: Math.abs(dy) > 0.5 ? dy : 0 };
}
