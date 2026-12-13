// The Dataset Studio's side of the boundary (`src-tauri/src/data.rs`, an
// adapter of the dataset and evaluation service the command line and agents
// use too). What can be asked is the service's table of operations: one
// `Request` per question or change, answered as `Answers` says.

import type { Answers } from '$lib/bindings/data/Answers';
import type { DatasetEntry } from '$lib/bindings/data/DatasetEntry';
import type { DrawRequest } from '$lib/bindings/data/DrawRequest';
import type { Drawing } from '$lib/bindings/data/Drawing';
import type { Request } from '$lib/bindings/data/Request';
import type { Answers as OptimizeAnswers } from '$lib/bindings/optimization/Answers';
import type { Request as OptimizeRequest } from '$lib/bindings/optimization/Request';
import type { Answers as TrainAnswers } from '$lib/bindings/training/Answers';
import type { Request as TrainRequest } from '$lib/bindings/training/Request';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { Preview, Region, RegionRequest } from './preview';

export type Op = Request['op'] & keyof Answers;

/** The service fills in what is left out; names and types are still checked. */
export type Loose<T> = T extends (infer I)[]
  ? T extends [unknown, ...unknown[]]
    ? T
    : Loose<I>[]
  : T extends object
    ? { [K in keyof T]?: Loose<T[K]> | undefined }
    : T;

export type Ask<O extends Op = Op> = { op: O } & Loose<Omit<Extract<Request, { op: O }>, 'op'>>;

/** The same of the training service (`ov-train`). */
export type TrainOp = TrainRequest['op'] & keyof TrainAnswers;
export type TrainAsk<O extends TrainOp = TrainOp> = { op: O } & Loose<Omit<Extract<TrainRequest, { op: O }>, 'op'>>;

/** The same of the optimization service (`ov-optimize`). */
export type OptimizeOp = OptimizeRequest['op'] & keyof OptimizeAnswers;
export type OptimizeAsk<O extends OptimizeOp = OptimizeOp> = { op: O } & Loose<Omit<Extract<OptimizeRequest, { op: O }>, 'op'>>;

export interface ShownSample {
  image: ImageInfo;
  /** The pixels masks cover in the colours of their classes, as a picture of its own. */
  areas: ImageInfo | null;
  drawing: Drawing;
}

export interface DataApi {
  /** Whom changes are recorded as unless the person says otherwise. */
  author(): Promise<string>;
  /**
   * Carries out one operation on the dataset at `path` (in `version`, or
   * the draft). Under the number `task` its progress can be asked and it
   * can be cancelled.
   */
  ask<O extends Op>(path: string, version: string | null, request: Ask<O>, by: string, task?: number | null): Promise<Answers[O]>;
  /** The same for experiments, models and the choice of samples. */
  train<O extends TrainOp>(path: string, request: TrainAsk<O>, by: string, task?: number | null): Promise<TrainAnswers[O]>;
  /** The same for searches for better settings. */
  optimize<O extends OptimizeOp>(path: string, request: OptimizeAsk<O>, by: string, task?: number | null): Promise<OptimizeAnswers[O]>;
  progress(task: number): Promise<[number, number] | null>;
  cancel(task: number): Promise<void>;
  /** The datasets in a folder and its subfolders. */
  find(folder: string): Promise<DatasetEntry[]>;
  close(path: string): Promise<void>;
  /** A PNG of at most `side` pixels. */
  thumbnail(path: string, version: string | null, sample: string, side: number): Promise<ArrayBuffer>;
  /** Shows a sample in the view `pane`; `hidden`: annotations and classes whose pixels are left out. */
  show(path: string, version: string | null, of: DrawRequest, hidden: string[], pane: string): Promise<ShownSample>;
  fetchPreview(handle: number, maxDimension: number): Promise<Preview>;
  fetchRegion(handle: number, region: RegionRequest): Promise<Region>;
  /** A file or folder to import from, or to write to. */
  pickFile(name: string, extensions: string[]): Promise<string | null>;
  pickTarget(suggested: string): Promise<string | null>;
}
