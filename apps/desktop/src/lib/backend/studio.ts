// The Calibration Studio's side of the boundary (`src-tauri/src/studio.rs`,
// an adapter of the headless service `ov-calib-studio`). The frontend keeps
// no calibration model: it sends `StudioCommand`s and tasks, and replaces
// its state with the returned `StudioView`.

import type { About } from '$lib/bindings/About';
import type { CalibrationComparison } from '$lib/bindings/CalibrationComparison';
import type { Correction } from '$lib/bindings/Correction';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { MeasureRequest } from '$lib/bindings/MeasureRequest';
import type { Method } from '$lib/bindings/Method';
import type { PlaneMeasurement } from '$lib/bindings/PlaneMeasurement';
import type { Plot } from '$lib/bindings/Plot';
import type { SavedCalibration } from '$lib/bindings/SavedCalibration';
import type { StudioCommand } from '$lib/bindings/StudioCommand';
import type { StudioError } from '$lib/bindings/StudioError';
import type { StudioLayer } from '$lib/bindings/StudioLayer';
import type { StudioView } from '$lib/bindings/StudioView';
import type { Task } from '$lib/bindings/Task';
import type { TransformedPoint } from '$lib/bindings/TransformedPoint';
import type { Preview, Region, RegionRequest } from './preview';

export interface TaskDone {
  view: StudioView;
  /** Images that could not be used, with the reason. */
  problems: [string, StudioError][];
}

export interface ShownView {
  info: ImageInfo;
  layers: StudioLayer[];
}

export interface StudioApi {
  methods(): Promise<Method[]>;
  state(): Promise<StudioView | null>;
  /** Opens a project file, or with `null` an empty project. */
  open(path: string | null): Promise<StudioView>;
  close(): Promise<void>;
  /** Several commands are one change, or none is applied. */
  edit(commands: StudioCommand[], expected: number): Promise<StudioView>;
  undo(): Promise<StudioView>;
  redo(): Promise<StudioView>;
  run(task: Task): Promise<TaskDone>;
  /** Steps done and in all of the running task; `null` when none runs. */
  progress(): Promise<[number, number] | null>;
  cancel(): Promise<void>;
  /** A view's picture with its overlays, or what a correction makes of it. */
  show(view: string, what: Correction | null): Promise<ShownView>;
  plots(): Promise<Plot[]>;
  measure(request: MeasureRequest): Promise<PlaneMeasurement>;
  transform(points: [number, number][]): Promise<TransformedPoint[]>;
  save(path: string, overwrite: boolean): Promise<StudioView>;
  saveTarget(path: string, overwrite: boolean): Promise<void>;
  saveCalibration(path: string, about: About, overwrite: boolean): Promise<[SavedCalibration, StudioView]>;
  compare(first: string, second: string): Promise<CalibrationComparison>;
  mark(path: string, status: string, note: string): Promise<SavedCalibration>;
  /** Why an image cannot belong to a calibration; empty: nothing speaks against it. */
  check(path: string, image: string): Promise<string[]>;
  fetchPreview(handle: number, maxDimension: number): Promise<Preview>;
  fetchRegion(handle: number, region: RegionRequest): Promise<Region>;
}
