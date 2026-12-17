// Where something that opens goes: beside what it opens at, inside the window.

export interface Place {
  left: number;
  top: number;
  /** The height it may have there. */
  height: number;
  side: 'below' | 'above';
}

/** Free around it at the edges of the window. */
const EDGE = 8;

export function placeAt(
  at: { left: number; right: number; top: number; bottom: number },
  size: { width: number; height: number },
  window: { width: number; height: number },
  { align, side, gap }: { align: 'start' | 'end'; side: 'below' | 'above'; gap: number },
): Place {
  const room = { below: window.height - at.bottom - gap - EDGE, above: at.top - gap - EDGE };
  const other = side === 'below' ? 'above' : 'below';
  // The other side only when it does not fit here and there is more room there.
  const chosen = size.height <= room[side] || room[side] >= room[other] ? side : other;
  const height = Math.max(0, room[chosen]);
  const high = Math.min(size.height, height);
  const left = align === 'start' ? at.left : at.right - size.width;
  return {
    left: Math.round(Math.max(EDGE, Math.min(left, window.width - EDGE - size.width))),
    top: Math.round(chosen === 'below' ? at.bottom + gap : at.top - gap - high),
    height,
    side: chosen,
  };
}
