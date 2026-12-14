// The measurement tool of one viewer pane: creating, selecting, moving,
// resizing and removing measurements, their undo history, and the backend's
// results (`measure_image`) for the image shown. Positions are pixels of
// the shown image. See `measure.ts` for the shapes and ADR 0032 for what
// may be physical.

import type { Backend } from '$lib/backend/api';
import { toBackendError } from '$lib/backend/api';
import type { CalibrationQuery } from '$lib/bindings/CalibrationQuery';
import type { MeasureShape } from '$lib/bindings/MeasureShape';
import type { Measurement } from '$lib/bindings/Measurement';
import type { OutputRef } from '$lib/bindings/OutputRef';
import type { PictureSpace } from '$lib/bindings/PictureSpace';
import { Form, formOf } from '$lib/graph/forms.svelte';
import type { Item } from '$lib/graph/item';
import {
  CLICKED,
  isClicked,
  type Measure,
  MeasureHistory,
  type MeasureKind,
  measurable,
  measureDistance,
  measureHandles,
  moveMeasureHandle,
  shapeFromDrag,
  shapeFromPoints,
} from './measure';

type Point = [number, number];
/** Image pixels to the screen (CSS pixels of the panel). */
export type PixelToScreen = (x: number, y: number) => Point;

/** How close (screen pixels) a press must be to grab a handle or an outline. */
const GRAB = 6;

export class MeasureTool {
  kind = $state<MeasureKind>('segment');
  /** The length unit asked for; null: the calibration's own. */
  unit = $state<string | null>(null);
  /** The calibrated mapping of the run to measure through; null: the image's own scale. */
  through = $state.raw<OutputRef | null>(null);
  /** The measurements of the shown image, newest last. */
  items = $state.raw<Measure[]>([]);
  selected = $state<number | null>(null);
  /** A shape being drawn: its points so far and the shape they make. */
  drawing = $state.raw<{ points: Point[]; shape: MeasureShape | null } | null>(null);
  /** A measurement being dragged, shown at its new place before it is committed. */
  dragging = $state.raw<{ id: number; handle: string; from: Point; before: MeasureShape; shape: MeasureShape } | null>(null);
  results = $state.raw(new Map<number, Measurement | { error: string }>());
  calibration = $state.raw<CalibrationQuery | null>(null);
  /** What the image shown is called, and where its positions are. */
  picture = $state.raw<{ name: string; space: PictureSpace } | null>(null);
  canUndo = $state(false);
  canRedo = $state(false);

  #histories = new Map<string, MeasureHistory>();
  #key = '';
  #handle: number | null = null;
  #version = 0;

  constructor(private readonly backendOf: () => Backend) {}

  private get backend(): Backend {
    return this.backendOf();
  }

  get #history(): MeasureHistory {
    let history = this.#histories.get(this.#key);
    if (!history) {
      history = new MeasureHistory();
      this.#histories.set(this.#key, history);
    }
    return history;
  }

  /**
   * The image shown: `key` names it across runs (its node and port), so
   * measurements stay on it when the workflow runs again; `handle` is the
   * image of this run they are measured on.
   */
  show(key: string, handle: number | null, picture: MeasureTool['picture'] = null): void {
    this.picture = picture;
    if (key === this.#key && handle === this.#handle) return;
    if (key !== this.#key) {
      this.#key = key;
      this.selected = null;
      this.drawing = null;
      this.dragging = null;
    }
    this.#handle = handle;
    this.calibration = null;
    if (handle !== null) {
      this.backend.imageCalibration(handle).then(
        (query) => {
          if (this.#handle !== handle) return;
          this.calibration = query;
          this.#chooseMapping(query);
        },
        () => {},
      );
    }
    this.#sync();
  }

  /**
   * Keeps the mapping chosen while the run still has it. Otherwise an image
   * without a scale of its own is measured through the only one that fits
   * it; with several the person chooses.
   */
  #chooseMapping(query: CalibrationQuery): void {
    const usable = query.mappings.filter((m) => m.problem === null);
    const same = usable.find((m) => m.node === this.through?.node && m.port === this.through.port);
    const only = query.status === 'calibrated' || usable.length !== 1 ? undefined : usable[0];
    this.setThrough(same ?? only ?? null);
  }

  setThrough(through: OutputRef | null): void {
    const next = through && { node: through.node, port: through.port };
    if (JSON.stringify(next) === JSON.stringify(this.through)) return;
    this.through = next;
    this.#measureAll();
  }

  setUnit(unit: string | null): void {
    this.unit = unit;
    this.#measureAll();
  }

  /** A measurement as something to use elsewhere; null without an image to measure on. */
  itemOf(measure: Measure): Item | null {
    const handle = this.#handle;
    const { picture } = this;
    if (handle === null || picture === null) return null;
    const values = this.backend.shapeValues(handle, measure.shape);
    return formOf(measure.label || `${measure.shape.shape} #${measure.id}`, new Form(picture.name, picture.space, values));
  }

  /** The measurement shown for `id`: while dragged, its new shape. */
  shapeOf(measure: Measure): MeasureShape {
    return this.dragging?.id === measure.id ? this.dragging.shape : measure.shape;
  }

  #sync(): void {
    const history = this.#history;
    this.items = history.items;
    this.canUndo = history.canUndo;
    this.canRedo = history.canRedo;
    if (this.selected !== null && !this.items.some((m) => m.id === this.selected)) this.selected = null;
    this.#measureAll();
  }

  /** Asks the backend for every measurement of the image; answers of an earlier request are dropped. */
  #measureAll(): void {
    const handle = this.#handle;
    const version = ++this.#version;
    if (handle === null) {
      this.results = new Map();
      return;
    }
    for (const measure of this.items) this.#measure(handle, version, measure.id, measure.shape);
  }

  #measure(handle: number, version: number, id: number, shape: MeasureShape): void {
    this.backend.measureImage(handle, shape, this.unit, this.through).then(
      (result) => {
        if (this.#version === version) this.results = new Map(this.results).set(id, result);
      },
      (error: unknown) => {
        if (this.#version === version) this.results = new Map(this.results).set(id, { error: toBackendError(error).message });
      },
    );
  }

  /** The measurement whose handle or outline is under a screen point, handle first. */
  hit(map: PixelToScreen, px: number, py: number): { id: number; handle: string } | null {
    const selected = this.items.find((m) => m.id === this.selected);
    if (selected) {
      for (const h of measureHandles(selected.shape)) {
        const [hx, hy] = map(h.x, h.y);
        if (Math.hypot(hx - px, hy - py) <= GRAB) return { id: selected.id, handle: h.id };
      }
    }
    for (const measure of [...this.items].reverse()) {
      if (measureDistance(measure.shape, map, px, py) <= GRAB) return { id: measure.id, handle: 'move' };
    }
    return null;
  }

  /** A press at image pixel `at` (screen point `px, py`). Returns true if the tool took it. */
  press(map: PixelToScreen, at: Point, px: number, py: number): boolean {
    const kind = this.kind;
    if (this.drawing && isClicked(kind)) {
      const points = [...this.drawing.points, at];
      this.drawing = { points, shape: shapeFromPoints(kind, points) };
      if (points.length === CLICKED[kind].ends) this.finish();
      return true;
    }
    const hit = this.hit(map, px, py);
    if (hit) {
      const measure = this.items.find((m) => m.id === hit.id)!;
      this.selected = hit.id;
      this.dragging = { id: hit.id, handle: hit.handle, from: at, before: measure.shape, shape: measure.shape };
      return true;
    }
    this.selected = null;
    if (isClicked(kind)) this.drawing = { points: [at], shape: null };
    else this.drawing = { points: [at, at], shape: shapeFromDrag(kind, at, at) };
    return true;
  }

  /** The pointer at image pixel `at` while pressed (or, for a polygon, while drawing). */
  move(at: Point): void {
    if (this.dragging) {
      const d = this.dragging;
      this.dragging = { ...d, shape: moveMeasureHandle(d.before, d.handle, at, d.from) };
      return;
    }
    if (this.drawing && !isClicked(this.kind)) {
      const start = this.drawing.points[0]!;
      this.drawing = { points: [start, at], shape: shapeFromDrag(this.kind, start, at) };
    }
  }

  /** The press ends: a drawn shape is added, a dragged one moved (both undoable). */
  release(): void {
    if (this.dragging) {
      const d = this.dragging;
      this.dragging = null;
      if (JSON.stringify(d.shape) !== JSON.stringify(d.before) && measurable(d.shape)) {
        this.#history.update(d.id, { shape: d.shape });
        this.#sync();
      }
      return;
    }
    if (this.drawing && !isClicked(this.kind)) {
      const shape = this.drawing.shape;
      this.drawing = null;
      if (shape && measurable(shape)) this.#add(shape);
    }
  }

  /** Finishes a shape clicked point by point (Enter, or a double click whose second press added the last point twice). */
  finish(dropLast = false): void {
    const points = this.drawing?.points ?? [];
    const kept = dropLast ? points.slice(0, -1) : points;
    const shape = isClicked(this.kind) ? shapeFromPoints(this.kind, kept) : null;
    this.drawing = null;
    if (shape && measurable(shape)) this.#add(shape);
  }

  /** Drops what is being drawn or dragged; true if there was something. */
  cancel(): boolean {
    const had = this.drawing !== null || this.dragging !== null;
    this.drawing = null;
    this.dragging = null;
    return had;
  }

  #add(shape: MeasureShape): void {
    const measure = this.#history.add(shape);
    this.selected = measure.id;
    this.#sync();
  }

  label(id: number, label: string): void {
    this.#history.update(id, { label: label.slice(0, 200) });
    this.#sync();
  }

  remove(id: number | null = this.selected): void {
    if (id === null) return;
    this.#history.remove(id);
    this.#sync();
  }

  clear(): void {
    this.#history.clear();
    this.#sync();
  }

  undo(): void {
    this.cancel();
    this.#history.undo();
    this.#sync();
  }

  redo(): void {
    this.cancel();
    this.#history.redo();
    this.#sync();
  }
}
