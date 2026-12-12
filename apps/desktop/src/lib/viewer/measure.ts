// Exploratory measurements in the image viewer (criterion 24, ADR 0032).
//
// A measurement is a shape drawn on the shown image in its pixel
// coordinates; the backend measures it (`measure_image`): in pixels always,
// physically only where the image's calibration and pixel mapping make
// that correct, with the limitation stated otherwise. Measurements are
// temporary: they belong to this window, are never part of the workflow
// and are not saved. Their undo history is their own, apart from the
// document's.

import type { MeasureShape } from '$lib/bindings/MeasureShape';
import type { MeasuredValue } from '$lib/bindings/MeasuredValue';

export type MeasureKind = MeasureShape['shape'];

export interface Measure {
  id: number;
  shape: MeasureShape;
  /** An annotation the person typed. */
  label: string;
}

/** A point of a measurement that can be dragged. */
export interface MeasureHandle {
  /** `move` moves the whole shape; `p<i>` a point; `radius` a circle's radius. */
  id: string;
  x: number;
  y: number;
}

type Point = [number, number];

/** Kinds clicked point by point: the points needed, and how many end it (`null`: the person does). */
export const CLICKED = {
  polygon: { least: 3, ends: null },
  polyline: { least: 2, ends: null },
  angle: { least: 3, ends: 3 },
} as const;
export type ClickedKind = keyof typeof CLICKED;
export const isClicked = (kind: MeasureKind): kind is ClickedKind => kind in CLICKED;

/** The shape clicked points make; `null` while there are too few. */
export function shapeFromPoints(kind: ClickedKind, ps: Point[]): MeasureShape | null {
  if (ps.length < CLICKED[kind].least) return null;
  if (kind === 'angle') return { shape: 'angle', from: ps[0]!, vertex: ps[1]!, to: ps[2]! };
  return { shape: kind, points: ps };
}

/** The shape a drag from `start` to `end` makes (the others are clicked point by point). */
export function shapeFromDrag(kind: Exclude<MeasureKind, ClickedKind>, start: Point, end: Point): MeasureShape {
  switch (kind) {
    case 'segment':
      return { shape: 'segment', from: [...start], to: [...end] };
    case 'circle':
      return { shape: 'circle', center: [...start], radius: Math.hypot(end[0] - start[0], end[1] - start[1]) };
    case 'rectangle':
      return {
        shape: 'rectangle',
        x: Math.min(start[0], end[0]),
        y: Math.min(start[1], end[1]),
        width: Math.abs(end[0] - start[0]),
        height: Math.abs(end[1] - start[1]),
      };
  }
}

/** The points the shape is drawn through (a circle as its centre and a point on it). */
function points(shape: MeasureShape): Point[] {
  switch (shape.shape) {
    case 'segment':
      return [shape.from, shape.to];
    case 'circle':
      return [shape.center, [shape.center[0] + shape.radius, shape.center[1]]];
    case 'rectangle':
      return [
        [shape.x, shape.y],
        [shape.x + shape.width, shape.y + shape.height],
      ];
    case 'polygon':
    case 'polyline':
      return shape.points;
    case 'angle':
      return [shape.from, shape.vertex, shape.to];
  }
}

/** A clicked shape through other points. */
function withPoints(shape: Extract<MeasureShape, { shape: ClickedKind }>, ps: Point[]): MeasureShape {
  return shapeFromPoints(shape.shape, ps) ?? shape;
}

function centroid(shape: MeasureShape): Point {
  if (shape.shape === 'circle') return shape.center;
  const ps = points(shape);
  return [ps.reduce((s, p) => s + p[0], 0) / ps.length, ps.reduce((s, p) => s + p[1], 0) / ps.length];
}

/** The handles of a shape: one per defining point, and one that moves it whole. */
export function measureHandles(shape: MeasureShape): MeasureHandle[] {
  const [cx, cy] = centroid(shape);
  const handles: MeasureHandle[] = shape.shape === 'circle' ? [] : [{ id: 'move', x: cx, y: cy }];
  if (shape.shape === 'circle') {
    handles.push({ id: 'move', x: shape.center[0], y: shape.center[1] }, { id: 'radius', x: shape.center[0] + shape.radius, y: shape.center[1] });
  } else {
    points(shape).forEach(([x, y], i) => handles.push({ id: `p${i}`, x, y }));
  }
  return handles;
}

/** The shape with handle `id` dragged to `to`; `from` is where the drag of `move` started. */
export function moveMeasureHandle(shape: MeasureShape, id: string, to: Point, from: Point): MeasureShape {
  if (id === 'move') {
    const [dx, dy] = [to[0] - from[0], to[1] - from[1]];
    switch (shape.shape) {
      case 'segment':
        return { ...shape, from: [shape.from[0] + dx, shape.from[1] + dy], to: [shape.to[0] + dx, shape.to[1] + dy] };
      case 'circle':
        return { ...shape, center: [shape.center[0] + dx, shape.center[1] + dy] };
      case 'rectangle':
        return { ...shape, x: shape.x + dx, y: shape.y + dy };
      case 'polygon':
      case 'polyline':
      case 'angle':
        return withPoints(shape, points(shape).map(([x, y]) => [x + dx, y + dy] as Point));
    }
  }
  switch (shape.shape) {
    case 'segment':
      return id === 'p0' ? { ...shape, from: [...to] } : { ...shape, to: [...to] };
    case 'circle':
      return { ...shape, radius: Math.hypot(to[0] - shape.center[0], to[1] - shape.center[1]) };
    case 'rectangle': {
      const [a, b] = points(shape) as [Point, Point];
      return shapeFromDrag('rectangle', id === 'p0' ? b : a, to);
    }
    case 'polygon':
    case 'polyline':
    case 'angle': {
      const index = Number(id.slice(1));
      return withPoints(shape, points(shape).map((p, i) => (i === index ? ([...to] as Point) : p)));
    }
  }
}

/** The outline of a shape as closed or open polylines, in image pixels (a circle as 64 segments). */
export function outline(shape: MeasureShape): { points: Point[]; closed: boolean } {
  switch (shape.shape) {
    case 'segment':
      return { points: [shape.from, shape.to], closed: false };
    case 'circle':
      return {
        points: Array.from({ length: 64 }, (_, i) => {
          const t = (2 * Math.PI * i) / 64;
          return [shape.center[0] + shape.radius * Math.cos(t), shape.center[1] + shape.radius * Math.sin(t)] as Point;
        }),
        closed: true,
      };
    case 'rectangle':
      return {
        points: [
          [shape.x, shape.y],
          [shape.x + shape.width, shape.y],
          [shape.x + shape.width, shape.y + shape.height],
          [shape.x, shape.y + shape.height],
        ],
        closed: true,
      };
    case 'polygon':
      return { points: shape.points, closed: true };
    case 'polyline':
    case 'angle':
      return { points: points(shape), closed: false };
  }
}

/** Screen distance from (px, py) to a shape's outline; `map` takes image pixels to the screen. */
export function measureDistance(shape: MeasureShape, map: (x: number, y: number) => Point, px: number, py: number): number {
  const { points: ps, closed } = outline(shape);
  const screen = ps.map(([x, y]) => map(x, y));
  let best = Infinity;
  const count = closed ? screen.length : screen.length - 1;
  for (let i = 0; i < count; i++) {
    const [ax, ay] = screen[i]!;
    const [bx, by] = screen[(i + 1) % screen.length]!;
    const [dx, dy] = [bx - ax, by - ay];
    const length = dx * dx + dy * dy;
    const t = length === 0 ? 0 : Math.max(0, Math.min(1, ((px - ax) * dx + (py - ay) * dy) / length));
    best = Math.min(best, Math.hypot(px - (ax + t * dx), py - (ay + t * dy)));
  }
  return best;
}

/** Whether a shape is big enough to measure (a click without a drag is not). */
export function measurable(shape: MeasureShape): boolean {
  switch (shape.shape) {
    case 'segment':
      return Math.hypot(shape.to[0] - shape.from[0], shape.to[1] - shape.from[1]) > 0;
    case 'circle':
      return shape.radius > 0;
    case 'rectangle':
      return shape.width > 0 && shape.height > 0;
    case 'polygon':
      return shape.points.length >= 3;
    case 'polyline':
      return shape.points.length >= 2;
    case 'angle':
      return [shape.from, shape.to].every((p) => p[0] !== shape.vertex[0] || p[1] !== shape.vertex[1]);
  }
}

function round(value: number): string {
  const magnitude = Math.abs(value);
  if (magnitude >= 1000) return value.toFixed(0);
  if (magnitude >= 100) return value.toFixed(1);
  if (magnitude >= 1) return value.toFixed(2);
  return value.toPrecision(3);
}

/** One measured value for people: physical when there is one, with the pixels beside it. */
export function formatValue(value: MeasuredValue): string {
  if (value.name === 'angle') {
    const pixels = `${round(value.pixels)}°`;
    return value.physical === null || round(value.physical) === round(value.pixels) ? `${value.name} ${pixels}` : `${value.name} ${round(value.physical)}° (${pixels} in the image)`;
  }
  const square = ['area'].includes(value.name);
  const px = `${round(value.pixels)} ${square ? 'px²' : 'px'}`;
  if (value.physical === null || value.unit === null) return `${value.name} ${px}`;
  return `${value.name} ${round(value.physical)} ${value.unit} (${px})`;
}

/** The main value of a measurement, drawn next to its shape. */
export function headline(shape: MeasureShape, values: readonly MeasuredValue[]): MeasuredValue | null {
  const wanted = { segment: 'length', circle: 'diameter', rectangle: 'area', polygon: 'area', polyline: 'length', angle: 'angle' }[shape.shape];
  return values.find((v) => v.name === wanted) ?? values[0] ?? null;
}

/**
 * The measurements of one view, with their own undo and redo. Every change
 * is a new list (the viewer's state is replaced, never mutated).
 */
export class MeasureHistory {
  #past: Measure[][] = [];
  #future: Measure[][] = [];
  #next = 1;

  constructor(public items: Measure[] = []) {}

  get canUndo(): boolean {
    return this.#past.length > 0;
  }
  get canRedo(): boolean {
    return this.#future.length > 0;
  }

  #change(items: Measure[]): Measure[] {
    this.#past.push(this.items);
    if (this.#past.length > 200) this.#past.shift();
    this.#future = [];
    this.items = items;
    return items;
  }

  add(shape: MeasureShape): Measure {
    const measure = { id: this.#next++, shape, label: '' };
    this.#change([...this.items, measure]);
    return measure;
  }
  update(id: number, changes: Partial<Omit<Measure, 'id'>>): void {
    this.#change(this.items.map((m) => (m.id === id ? { ...m, ...changes } : m)));
  }
  remove(id: number): void {
    this.#change(this.items.filter((m) => m.id !== id));
  }
  clear(): void {
    if (this.items.length > 0) this.#change([]);
  }
  undo(): void {
    const previous = this.#past.pop();
    if (!previous) return;
    this.#future.push(this.items);
    this.items = previous;
  }
  redo(): void {
    const next = this.#future.pop();
    if (!next) return;
    this.#past.push(this.items);
    this.items = next;
  }
}
