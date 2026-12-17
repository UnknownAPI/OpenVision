// Draws an overlay on a 2D canvas in screen coordinates. Generic over the
// primitives the backend sends (`Shape`); nothing here knows a value type.

import type { Overlay } from '$lib/bindings/Overlay';
import type { LineStyle } from '$lib/bindings/LineStyle';

/** Maps a point of the overlay's frame to the screen. */
export type ToScreen = (x: number, y: number) => [number, number];

/** Colours a workflow may give (`std.draw`): checked again here, since the canvas must not get arbitrary text. */
const COLOR = /^(#[0-9a-f]{3}|#[0-9a-f]{6}|black|blue|cyan|gray|green|lime|magenta|orange|purple|red|white|yellow)$/;

/** The colour a workflow gave an overlay, if it is one the viewer accepts. */
export function workflowColor(overlay: Overlay): string | null {
  const color = overlay.style?.color?.toLowerCase() ?? null;
  return color !== null && COLOR.test(color) ? color : null;
}

/** Where the label a workflow gave an overlay is drawn: next to its first shape. */
export function labelAnchor(overlay: Overlay, map: ToScreen, unit: number): [number, number] | null {
  const shape = overlay.shapes[0];
  if (!shape) return null;
  switch (shape.kind) {
    case 'circle': {
      const [x, y] = map(shape.x, shape.y);
      return [x + shape.radius * unit * Math.SQRT1_2, y - shape.radius * unit * Math.SQRT1_2];
    }
    case 'polyline': {
      const first = shape.points[0];
      return first ? map(first[0], first[1]) : null;
    }
    default:
      return map(shape.x, shape.y);
  }
}

/** How much of the stroke's opacity a fill has. */
export const FILL_OPACITY = 0.25;

/** The dash pattern of a line style, in screen pixels, for lines `width` wide. */
export function dashes(line: LineStyle, width: number): number[] {
  const w = Math.max(1, width);
  if (line === 'dashed') return [6 * w, 4 * w];
  if (line === 'dotted') return [w, 2 * w];
  return [];
}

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
  style: { color: string; width: number; opacity: number; line?: LineStyle; fill?: boolean; labels?: boolean },
  withHandles: boolean,
  selected: string | null = null,
  near: string | null = null,
): void {
  context.save();
  // A colour the workflow chose (a pass/fail drawing) wins over the layer's.
  const color = workflowColor(overlay) ?? style.color;
  context.strokeStyle = color;
  context.fillStyle = color;
  context.lineWidth = style.width;
  context.globalAlpha = Math.max(0, Math.min(1, style.opacity));
  context.font = '11px ui-monospace, monospace';
  // A line style or fill the workflow chose wins over the layer's.
  const line = overlay.style?.line ?? style.line ?? 'solid';
  const fill = overlay.style?.fill ?? style.fill ?? false;
  context.setLineDash(dashes(line, style.width));
  const text = style.labels !== false;
  const filled = () => {
    if (!fill) return;
    const alpha = context.globalAlpha;
    context.globalAlpha = alpha * FILL_OPACITY;
    context.fill();
    context.globalAlpha = alpha;
  };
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
        if (shape.closed) {
          context.closePath();
          filled();
        }
        context.stroke();
        break;
      }
      case 'circle': {
        const [x, y] = map(shape.x, shape.y);
        context.arc(x, y, Math.max(0, shape.radius * unit), 0, 2 * Math.PI);
        filled();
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
          if (text) context.fillText(axis === 0 ? 'x' : 'y', ex + 2, ey + 2);
        });
        if (text) context.fillText(shape.name, x + 4, y - 4);
        break;
      }
      case 'label': {
        const [x, y] = map(shape.x, shape.y);
        if (text) context.fillText(shape.text, x, y);
        break;
      }
    }
  }
  const label = overlay.style?.label;
  if (label && text) {
    const anchor = labelAnchor(overlay, map, unit);
    if (anchor) context.fillText(label, anchor[0] + 6, anchor[1] - 6);
  }
  context.setLineDash([]);
  if (withHandles) {
    for (const handle of overlay.handles ?? []) {
      const [x, y] = map(handle.x, handle.y);
      // Larger under the hand; one that turns the shape is round.
      const half = HANDLE_SIZE + (handle.id === near ? 1.5 : 0);
      // A handle that inserts a vertex is hollow: dragging it adds one.
      if (handle.role === 'insert') context.strokeRect(x - half + 0.5, y - half + 0.5, 2 * half - 1, 2 * half - 1);
      else {
        context.beginPath();
        if (handle.role === 'rotate') context.arc(x, y, half + 0.5, 0, 2 * Math.PI);
        else context.rect(x - half, y - half, 2 * half, 2 * half);
        context.fill();
        context.save();
        context.strokeStyle = 'rgba(0, 0, 0, 0.55)';
        context.lineWidth = 1;
        context.stroke();
        context.restore();
      }
      // The selected handle (moved by the arrow keys) is ringed.
      if (handle.id === selected) context.strokeRect(x - HANDLE_SIZE - 2.5, y - HANDLE_SIZE - 2.5, 2 * HANDLE_SIZE + 5, 2 * HANDLE_SIZE + 5);
    }
  }
  context.restore();
}
