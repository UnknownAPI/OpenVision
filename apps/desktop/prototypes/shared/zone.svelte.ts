// The zone the surface is inspected in, as it is while the hand changes it.
import { runs, type P } from './runs.svelte';
export interface Box { x: number; y: number; w: number; h: number; angle: number }
class Zone {
  box = $state.raw<Box>({ x: 318, y: 214, w: 170, h: 105, angle: 2.2 });
  /** Where the taught zone lies on the part of the picture shown. */
  home(): Box {
    const m = (runs.current.outputs.matches as { position: P; angle: number }[])[0] ?? { position: { x: 320, y: 240 }, angle: 0 };
    const a = (m.angle * Math.PI) / 180;
    return { x: m.position.x + -10 * Math.cos(a) + 22.5 * Math.sin(a), y: m.position.y + -10 * Math.sin(a) - 22.5 * Math.cos(a), w: 170, h: 105, angle: m.angle };
  }
  moved(was: Box, by: 'move' | 'turn' | { sx: number; sy: number }, from: P, to: P, keep: boolean, free: boolean): Box {
    const d = { x: to.x - from.x, y: to.y - from.y };
    if (by === 'move') return { ...was, x: was.x + (keep && Math.abs(d.x) < Math.abs(d.y) ? 0 : d.x), y: was.y + (keep && Math.abs(d.x) >= Math.abs(d.y) ? 0 : d.y) };
    if (by === 'turn') {
      const a = (Math.atan2(to.y - was.y, to.x - was.x) * 180) / Math.PI + 90;
      const round = Math.round(a / 15) * 15;
      return { ...was, angle: keep ? round : !free && Math.abs(a) < 1 ? 0 : Math.round(a * 10) / 10 };
    }
    const r = (was.angle * Math.PI) / 180;
    const along = { x: d.x * Math.cos(r) + d.y * Math.sin(r), y: -d.x * Math.sin(r) + d.y * Math.cos(r) };
    const w = Math.max(6, was.w + by.sx * along.x);
    const h = Math.max(6, was.h + by.sy * along.y);
    // The opposite side stays where it is.
    const s = { x: (by.sx * (w - was.w)) / 2, y: (by.sy * (h - was.h)) / 2 };
    return { ...was, w, h, x: was.x + s.x * Math.cos(r) - s.y * Math.sin(r), y: was.y + s.x * Math.sin(r) + s.y * Math.cos(r) };
  }
}
export const zone = new Zone();
