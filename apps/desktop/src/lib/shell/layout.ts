// Where the sheets lie. Widths are pixels: a wider window gives its room to the
// graph, not to the panels. What does not fit becomes smaller first, and only
// then is a panel left out for as long as there is no room for it.

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

/** What the person wants. Kept as it is also while the window is too small for it. */
export interface Wishes {
  side: boolean;
  inspector: boolean;
  viewer: boolean;
  lower: boolean;
  /** Two documents beside each other. */
  split: boolean;
  sideWidth: number;
  inspectorWidth: number;
  /** Of the room the graph and the picture share. */
  viewerShare: number;
  splitShare: number;
  lowerHeight: number;
  /** Asked for last: it stays when only one of the two has room. */
  latest: 'side' | 'inspector';
}

export const EDGE = 10;
export const GAP = 10;
const TOOLS = 44;
/** The bar along the top of the window, on its ground; the sheets begin below it. */
/** How long the properties stay after the last thing chosen was let go, in ms. */
export const LINGER = 250;
export const BAR = { y: 4, h: 36 };
const TOP = BAR.y + BAR.h + 4;
export const SIDE = { min: 220, max: 480, usual: 264 };
export const INSPECTOR = { min: 230, max: 600, usual: 280 };
export const LOWER = { min: 120, usual: 250 };
export const VIEWER = { min: 190, usual: 0.4 };
const GRAPH = { min: 240, high: 140 };
const MIDDLE = 360;
/** With less than this the picture lies below the graph, not beside it. */
const BESIDE = 560;

export interface Layout {
  side: Box;
  graph: Box;
  beside: Box;
  viewer: Box;
  lower: Box;
  inspector: Box;
  tools: Box;
  bar: Box;
  shown: { side: boolean; inspector: boolean; viewer: boolean; lower: boolean; split: boolean };
  /** The picture lies below the graph. */
  stacked: boolean;
  /** How far each can be pulled in this window. */
  most: { side: number; inspector: number; lower: number };
}

const within = (v: number, low: number, high: number) => Math.min(Math.max(v, low), Math.max(low, high));

/** Boxes of everything, also of what is not shown: where it goes to and comes from. */
export function arrange(width: number, height: number, wish: Wishes, ratio = 1): Layout {
  const snap = (v: number) => Math.round(v * ratio) / ratio;
  const room = Math.max(0, width - 2 * EDGE);
  const high = Math.max(0, height - TOP - EDGE);

  const shown = { side: wish.side, inspector: wish.inspector, viewer: wish.viewer, lower: wish.lower, split: wish.split };
  const least = (side: boolean, inspector: boolean) => (side ? SIDE.min + GAP : 0) + (inspector ? INSPECTOR.min + GAP : 0) + MIDDLE;
  if (shown.side && shown.inspector && least(true, true) > room) shown[wish.latest === 'side' ? 'inspector' : 'side'] = false;

  let side = within(wish.sideWidth, SIDE.min, SIDE.max);
  let inspector = within(wish.inspectorWidth, INSPECTOR.min, INSPECTOR.max);
  const taken = (s: number, i: number) => (shown.side ? s + GAP : 0) + (shown.inspector ? i + GAP : 0);
  const over = taken(side, inspector) + MIDDLE - room;
  if (over > 0) {
    // Both give up in proportion to what they have above their least.
    const [a, b] = [shown.side ? side - SIDE.min : 0, shown.inspector ? inspector - INSPECTOR.min : 0];
    const share = a + b > 0 ? Math.min(1, over / (a + b)) : 0;
    side -= a * share;
    inspector -= b * share;
  }
  side = snap(side);
  inspector = snap(inspector);

  const left = EDGE + (shown.side ? side + GAP : 0);
  const right = width - EDGE - (shown.inspector ? inspector + GAP : 0);
  const middle = Math.max(0, right - left);
  const floor = height - EDGE - TOOLS - GAP;
  const tall = Math.max(0, floor - TOP);

  // Three on top of each other: what is below gives way first.
  const above = (shown.viewer && middle < BESIDE ? 2 * (GRAPH.high + 50) + GAP : GRAPH.high) + GAP;
  const lower = snap(within(wish.lowerHeight, LOWER.min, tall - above));
  const upper = Math.max(0, tall - (shown.lower ? lower + GAP : 0));

  const stacked = shown.viewer && middle < (shown.split ? 1000 : BESIDE);
  let graph: Box;
  let viewer: Box;
  if (stacked) {
    const part = snap(within((upper - GAP) * wish.viewerShare, 100, upper - GAP - 100));
    graph = { x: left, y: TOP, w: middle, h: Math.max(0, upper - part - GAP) };
    viewer = { x: left, y: TOP + upper - part, w: middle, h: part };
  } else {
    const part = snap(within((middle - GAP) * wish.viewerShare, VIEWER.min, middle - GAP - GRAPH.min));
    graph = { x: left, y: TOP, w: shown.viewer ? middle - part - GAP : middle, h: upper };
    viewer = { x: right - part, y: TOP, w: part, h: upper };
  }
  const first = snap(within((graph.w - GAP) * wish.splitShare, 160, graph.w - GAP - 160));
  const beside = { ...graph, x: graph.x + first + GAP, w: graph.w - first - GAP };
  if (shown.split) graph = { ...graph, w: first };

  return {
    side: { x: EDGE, y: TOP, w: side, h: high },
    inspector: { x: width - EDGE - inspector, y: TOP, w: inspector, h: high },
    graph,
    beside,
    viewer,
    lower: { x: left, y: floor - lower, w: middle, h: lower },
    bar: { x: EDGE, y: BAR.y, w: Math.max(0, width - 2 * EDGE), h: BAR.h },
    tools: { x: left, y: floor + GAP, w: middle, h: TOOLS },
    shown,
    stacked,
    most: {
      side: Math.max(SIDE.min, Math.min(SIDE.max, room - MIDDLE - GAP - (shown.inspector ? inspector + GAP : 0))),
      inspector: Math.max(INSPECTOR.min, Math.min(INSPECTOR.max, room - MIDDLE - GAP - (shown.side ? side + GAP : 0))),
      lower: Math.max(LOWER.min, tall - above),
    },
  };
}
