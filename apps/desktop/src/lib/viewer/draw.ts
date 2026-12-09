// Draws an overlay on a 2D canvas in screen coordinates. Generic over the
// primitives the backend sends (`Shape`); nothing here knows a value type.

import type { Overlay } from '$lib/bindings/Overlay';

/** Maps a point of the overlay's frame to the screen. */
export type ToScreen = (x: number, y: number) => [number, number];

/** Half the side of a drawn handle, in screen pixels. */
export const HANDLE_SIZE = 4;

/**
 * Draws `overlay`. `unit` is screen pixels per unit of the frame (for radii
 * and axis lengths), `extent` how far an unbounded line is drawn.
 */
export function drawOverlay(
  context: CanvasRenderingContext2D,
  overlay: Overlay,
  map: ToScreen,
  unit: number,
  extent: number,
  style: { color: string; width: number; opacity: number },
  withHandles: boolean,
): void {
  context.save();
  context.strokeStyle = style.color;
  context.fillStyle = style.color;
  context.lineWidth = style.width;
  context.globalAlpha = Math.max(0, Math.min(1, style.opacity));
  context.font = '11px ui-monospace, monospace';
  for (const shape of overlay.shapes) {
    context.beginPath();
    switch (shape.kind) {
      case 'point': {
        const [x, y] = map(shape.x, shape.y);
        context.moveTo(x - 4, y);
        context.lineTo(x + 4, y);
        context.moveTo(x, y - 4);
        context.lineTo(x, y + 4);
        context.stroke();
        break;
      }
      case 'polyline': {
        shape.points.forEach(([px, py], index) => {
          const [x, y] = map(px, py);
          if (index === 0) context.moveTo(x, y);
          else context.lineTo(x, y);
        });
        if (shape.closed) context.closePath();
        context.stroke();
        break;
      }
      case 'circle': {
        const [x, y] = map(shape.x, shape.y);
        context.arc(x, y, Math.max(0, shape.radius * unit), 0, 2 * Math.PI);
        context.stroke();
        break;
      }
      case 'line': {
        const length = Math.hypot(shape.dx, shape.dy);
        if (length === 0) break;
        const [x, y] = map(shape.x, shape.y);
        const [dx, dy] = [shape.dx / length, shape.dy / length];
        const [ax, ay] = map(shape.x + dx, shape.y + dy);
        // The direction on screen, scaled to reach beyond the panel.
        const [sx, sy] = [ax - x, ay - y];
        const scale = extent / Math.max(Math.hypot(sx, sy), 1e-9);
        context.moveTo(x - sx * scale, y - sy * scale);
        context.lineTo(x + sx * scale, y + sy * scale);
        context.stroke();
        break;
      }
      case 'axes': {
        const [x, y] = map(shape.x, shape.y);
        const length = shape.length * unit;
        const ends = [shape.angle, shape.angle + Math.PI / 2].map(
          (angle) => [x + Math.cos(angle) * length, y + Math.sin(angle) * length] as const,
        );
        ends.forEach(([ex, ey], axis) => {
          context.beginPath();
          context.moveTo(x, y);
          context.lineTo(ex, ey);
          context.stroke();
          context.fillText(axis === 0 ? 'x' : 'y', ex + 2, ey + 2);
        });
        context.fillText(shape.name, x + 4, y - 4);
        break;
      }
      case 'label': {
        const [x, y] = map(shape.x, shape.y);
        context.fillText(shape.text, x, y);
        break;
      }
    }
  }
  if (withHandles) {
    for (const handle of overlay.handles ?? []) {
      const [x, y] = map(handle.x, handle.y);
      context.fillRect(x - HANDLE_SIZE, y - HANDLE_SIZE, 2 * HANDLE_SIZE, 2 * HANDLE_SIZE);
    }
  }
  context.restore();
}
