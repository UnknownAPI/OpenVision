// The boundary between the frontend and the Rust backend.
//
// All data types are generated from the Rust definitions (src/lib/bindings).
// The frontend holds no workflow model of its own: every mutation is sent as
// a command and answered with a complete `DocumentState` snapshot.

import type { Leaving, Sure } from '$lib/shell/confirm.svelte';
import type { Conversion } from '$lib/bindings/Conversion';
import type { Reach } from '$lib/bindings/Reach';
import type { Size } from '$lib/bindings/Size';
import type { WireEnd } from '$lib/bindings/WireEnd';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import type { ImageRelation } from '$lib/bindings/ImageRelation';
import type { Plot } from '$lib/bindings/Plot';
import type { TensorWindow } from '$lib/bindings/TensorWindow';
import type { PlacementRef } from '$lib/bindings/PlacementRef';
import type { CalibrationQuery } from '$lib/bindings/CalibrationQuery';
import type { Assumption } from '$lib/bindings/Assumption';
import type { Carry } from '$lib/bindings/Carry';
import type { PictureSpace } from '$lib/bindings/PictureSpace';
import type { ShapeValue } from '$lib/bindings/ShapeValue';
import type { MeasureShape } from '$lib/bindings/MeasureShape';
import type { Measurement } from '$lib/bindings/Measurement';
import type { BatchProgress } from '$lib/bindings/BatchProgress';
import type { BatchReport } from '$lib/bindings/BatchReport';
import type { BatchRequest } from '$lib/bindings/BatchRequest';
import type { Breakpoint } from '$lib/bindings/Breakpoint';
import type { Catalog } from '$lib/bindings/Catalog';
import type { DatasetEdit } from '$lib/bindings/DatasetEdit';
import type { DatasetView } from '$lib/bindings/DatasetView';
import type { DebugCommand } from '$lib/bindings/DebugCommand';
import type { DebugSettings } from '$lib/bindings/DebugSettings';
import type { Patch } from '$lib/bindings/data/Patch';
import type { PreviewRequest } from '$lib/bindings/PreviewRequest';
import type { LastChange } from '$lib/bindings/LastChange';
import type { PreviewView } from '$lib/bindings/PreviewView';
import type { WatchView } from '$lib/bindings/WatchView';
import type { ExpressionAnswer } from '$lib/bindings/ExpressionAnswer';
import type { Answers as WorkbenchAnswers } from '$lib/bindings/workbench/Answers';
import type { ProfileView } from '$lib/bindings/workbench/ProfileView';
import type { RecordingView } from '$lib/bindings/workbench/RecordingView';
import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
import type { ExperimentView } from '$lib/bindings/workbench/ExperimentView';
import type { Request as WorkbenchRequest } from '$lib/bindings/workbench/Request';
import type { Diagnostic } from '$lib/bindings/Diagnostic';
import type { Copied } from '$lib/bindings/Copied';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { DiskStatus } from '$lib/bindings/DiskStatus';
import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { ErrorView } from '$lib/bindings/ErrorView';
import type { ExpressionCheck } from '$lib/bindings/ExpressionCheck';
import type { ExpressionTarget } from '$lib/bindings/ExpressionTarget';
import type { Fragment } from '$lib/bindings/Fragment';
import type { Histogram } from '$lib/bindings/Histogram';
import type { Position } from '$lib/bindings/Position';
import type { ImageHandle } from '$lib/bindings/ImageHandle';
import type { PinnedImage } from '$lib/bindings/PinnedImage';
import type { PixelRect } from '$lib/bindings/PixelRect';
import type { Placement } from '$lib/bindings/Placement';
import type { PlacementCandidate } from '$lib/bindings/PlacementCandidate';
import type { LayoutUpdate } from '$lib/bindings/LayoutUpdate';
import type { Literal } from '$lib/bindings/Literal';
import type { NodeId } from '$lib/bindings/NodeId';
import type { Overlay } from '$lib/bindings/Overlay';
import type { PortDirection } from '$lib/bindings/PortDirection';
import type { PortId } from '$lib/bindings/PortId';
import type { PortRef } from '$lib/bindings/PortRef';
import type { FeatureMap } from '$lib/bindings/FeatureMap';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import type { ResourceReference } from '$lib/bindings/ResourceReference';
import type { ResourceSummary } from '$lib/bindings/ResourceSummary';
import type { ResourceUse } from '$lib/bindings/ResourceUse';
import type { Profile } from '$lib/bindings/Profile';
import type { RunProgressView } from '$lib/bindings/RunProgressView';
import type { PauseView } from '$lib/bindings/PauseView';
import type { RunView } from '$lib/bindings/RunView';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { Type } from '$lib/bindings/Type';
import type { OutputRef } from '$lib/bindings/OutputRef';
import type { DataApi, Loose } from './data';
import type { StudioApi } from './studio';
import type { Preview, Region, RegionRequest } from './preview';

export type WorkbenchOp = WorkbenchRequest['op'] & keyof WorkbenchAnswers;
export type WorkbenchAsk<O extends WorkbenchOp = WorkbenchOp> = { op: O } & Loose<Omit<Extract<WorkbenchRequest, { op: O }>, 'op'>>;

/** A demonstration with one value: its pictures are fetched with `fetchLearning`. */
export interface DemonstrationShown {
  before: ImageInfo;
  after: ImageInfo;
  values: Record<string, string>;
}

/** The documents open in the window, by a number never given twice. */
export interface DocumentsApi {
  /** Oldest first; there is one from the start. */
  list(): Promise<number[]>;
  /** One more, empty. */
  add(): Promise<number>;
  /** The open document that shows this file, however the path is written. */
  of(path: string): Promise<number | null>;
  /** Without a question: the window has asked. */
  close(id: number): Promise<boolean>;
  /**
   * Opens the copy of an experiment as a document of its own, edited like any
   * other but kept in its experiment file; the one open already is said.
   */
  openExperiment(file: string): Promise<number>;
  /** Everything below as this document has it. */
  at(id: number): Backend;
}

export interface Backend {
  documents: DocumentsApi;
  /** The Calibration Studio (`backend/studio.ts`). */
  studio: StudioApi;
  /** Datasets, annotations and evaluation (`backend/data.ts`). */
  data: DataApi;
  getCatalog(): Promise<Catalog>;
  getDocument(): Promise<DocumentState>;
  newDocument(): Promise<DocumentState>;
  openDocument(path: string): Promise<DocumentState>;
  /** A new workflow file `target` with the content of `template`, which is never written. */
  newFromTemplate(template: string, target: string): Promise<DocumentState>;
  /**
   * `null` saves to the document's current path. Refused with
   * `externally_modified` when another program changed the file, unless
   * `overwrite` says the person decided to replace it.
   */
  saveDocument(path: string | null, overwrite?: boolean): Promise<DocumentState>;
  /** Whether the document's file is still what was read or written. */
  diskStatus(): Promise<DiskStatus>;
  /** Replaces the document with its file; one change that undo reverts. */
  reloadDocument(): Promise<DocumentState>;
  /**
   * `expectedRevision` is the revision of the document the edit was made
   * on; the backend refuses the edit (`stale_revision`) if the document
   * has changed since.
   */
  applyEdit(command: EditCommand, expectedRevision: number | null): Promise<DocumentState>;
  /**
   * Applies several commands as one change: one revision and one undo
   * step, or nothing if any of them is refused.
   */
  applyEdits(commands: EditCommand[], expectedRevision: number | null): Promise<DocumentState>;
  /** Like `applyEdits`, for a change that nodes of the graph of `subgraph` make room for: they move in the same undo step. */
  applyEditsMoving(commands: EditCommand[], expectedRevision: number | null, subgraph: SubgraphId | null, moves: Record<NodeId, Position>): Promise<DocumentState>;
  /** What differs from the saved file, or from the workflow file `other`; changes nothing. */
  documentChanges(other: string | null): Promise<DocumentChanges>;
  /** What the node `command` would add finds in the graph it is brought to; changes nothing. */
  insertionOffer(command: EditCommand): Promise<InsertionOffer>;
  /** The node types that take something `node` gives. */
  followers(subgraph: SubgraphId | null, node: NodeId): Promise<NodeTypeId[]>;
  /** The nodes that could stand at the other end of a connection that begins at this port; what is made for it first. */
  wireEnds(subgraph: SubgraphId | null, node: NodeId, port: PortId, direction: PortDirection): Promise<WireEnd[]>;
  /** The nodes that make of what `from` gives something `to` takes. */
  conversions(subgraph: SubgraphId | null, from: PortRef, to: PortRef): Promise<Conversion[]>;
  /** What a node reads and what reads it, however much lies between. */
  reach(subgraph: SubgraphId | null, node: NodeId): Promise<Reach>;
  /** Where the nodes of a graph would stand in order, drawn in these sizes; changes nothing. */
  arrangement(subgraph: SubgraphId | null, sizes: Record<NodeId, Size>): Promise<Record<NodeId, Position>>;
  /**
   * The ports a connection starting at this port could end at, judged by the
   * compiler. `subgraph` is the graph the port is in; `null` is the
   * workflow's own.
   */
  connectionCandidates(
    subgraph: SubgraphId | null,
    node: NodeId,
    port: PortId,
    direction: PortDirection,
  ): Promise<PortRef[]>;
  /** What the compiler makes of `text` as the expression of `target`; changes nothing. */
  checkExpression(subgraph: SubgraphId | null, target: ExpressionTarget, text: string): Promise<ExpressionCheck>;
  /**
   * How a constant of `type` is drawn over an image of its frame or, with a
   * placement, over an image of the frame the placement maps it to; changes
   * nothing.
   */
  literalOverlays(type: Type, literal: Literal, placement?: Placement | null): Promise<Overlay[]>;
  /** Overlays of the placement's `from` frame, in its `to` frame (`ov_session::place_overlays`). */
  placeOverlays(overlays: Overlay[], placement: Placement): Promise<Overlay[]>;
  /**
   * The constant with handle `handle` of its overlay moved to (x, y) in its
   * frame, or in the frame a placement maps it to (the point is mapped back,
   * the constant keeps its frame); changes nothing. The caller applies the
   * result as an edit.
   */
  moveHandle(type: Type, literal: Literal, handle: string, x: number, y: number, placement?: Placement | null): Promise<Literal>;
  /** The constant moved as a whole, from under `from` to under `to`; changes nothing. */
  moveShape(type: Type, literal: Literal, from: [number, number], to: [number, number], placement?: Placement | null): Promise<Literal>;
  /** The constant without what a handle stands for (a vertex); changes nothing. */
  removeHandle(type: Type, literal: Literal, handle: string): Promise<Literal>;
  /**
   * Outputs of the last run that place frame `frame` in the frame of image
   * `image` (fixtures, transforms); a stale one carries a problem.
   */
  placementsFor(image: ImageHandle, frame: string): Promise<PlacementCandidate[]>;
  /**
   * The literal of a value of `type` created from the points of its
   * creation gesture (`TypeDefinition.creation`), in image frame `frame`;
   * through a placement it is created in the placement's own frame.
   * Changes nothing: the caller applies it as one edit.
   */
  createGeometry(type: Type, frame: string, points: [number, number][], placement?: Placement | null): Promise<Literal>;
  undo(): Promise<DocumentState>;
  redo(): Promise<DocumentState>;
  updateLayout(update: LayoutUpdate): Promise<DocumentState>;
  runWorkflow(reuse?: boolean): Promise<RunView>;
  cancelRun(): Promise<void>;
  /** What the run in progress has done so far; `null` when none is running. */
  runProgress(): Promise<RunProgressView | null>;
  getLastRun(): Promise<RunView | null>;
  /**
   * Runs the workflow under the debugger (docs/debugging.md); answers when
   * the run ends, like `runWorkflow`. Meanwhile `debugState` tells where it
   * waits and `debugCommand` moves it on; `cancelRun` stops it.
   */
  debugWorkflow(settings: DebugSettings, runTo?: Breakpoint | null): Promise<RunView>;
  /** Where the debug run waits; `null` while it runs or when there is none. */
  debugState(): Promise<PauseView | null>;
  /** False when the command does not apply (a step while running). */
  debugCommand(command: DebugCommand): Promise<boolean>;
  /** Replaces what the debug run in progress stops at and shows; refused when an expression is none. */
  setDebugSettings(settings: DebugSettings): Promise<void>;
  /** The value of an expression where the debug run waits; `null` while it does not. */
  debugEvaluate(text: string): Promise<WatchView | null>;
  /**
   * Computes a node with changes that are not in the document
   * (docs/experiments.md). A newer preview stops and replaces an older one,
   * whose answer is then refused (`superseded`).
   */
  preview(request: PreviewRequest): Promise<PreviewView>;
  cancelPreview(): Promise<void>;
  /**
   * What the last change did to the results of the last run, with those from
   * before it; nothing runs for it. `null`: there is nothing to compare. The
   * pictures from before can be fetched until the next change or run.
   */
  lastChange(): Promise<LastChange | null>;
  /** Applies a patch made for the workflow as it is in its file: one change, not saved. */
  applyPatch(patch: Patch): Promise<DocumentState>;
  /** Runs the document a few times and says where the time and the memory went. */
  profileWorkflow(): Promise<ProfileView>;
  /** Runs the document once and keeps what happened in a new folder. */
  recordWorkflow(to: string): Promise<RecordingView>;
  /** What one value does to the picture of a demonstration, by the nodes themselves. */
  demonstrate(id: string, value: number): Promise<DemonstrationShown>;
  /** Pixels of a picture of `demonstrate`. */
  fetchLearning(handle: ImageHandle, maxDimension: number): Promise<Preview>;
  /** Which steps of a tutorial hold in the document; `shown` is the type of the node one looks at. */
  stepsReached(id: string, shown: string | null): Promise<boolean[]>;
  /** An example or tutorial in a folder of this program; `fresh` in a new one. */
  beginExample(id: string, fresh: boolean): Promise<Copied>;
  /** Long work of this window that belongs to no dataset. */
  windowTasks(): Promise<TaskRecord[]>;
  cancelWindowTask(task: string): Promise<TaskRecord>;
  /** Keeps what is not saved as an experiment in a new file; the document stays as it is. */
  setAside(name: string, to: string): Promise<ExperimentView>;
  /** The experiment file this document is the copy of; `null` for a workflow. */
  documentExperiment(): Promise<string | null>;
  /** Writes this document, the copy of an experiment, back into its experiment file. */
  keepExperimentCopy(): Promise<DocumentState>;
  /** Types and computes an expression over the values of the last run; nothing runs. */
  evaluateExpression(text: string): Promise<ExpressionAnswer>;
  /** The operations on files the command line and agents have too (`ov_workbench`). */
  workbench<O extends WorkbenchOp>(request: WorkbenchAsk<O>): Promise<WorkbenchAnswers[O]>;
  /** Runs the debug run on to `target` and pauses there once; false without a debug run. */
  debugRunTo(target: Breakpoint): Promise<boolean>;
  /** Fetches pixels for an image handle over the binary preview channel. */
  fetchPreview(handle: ImageHandle, maxDimension?: number): Promise<Preview>;
  /**
   * Fetches a rectangle of an image's source pixels, reduced by 2^level,
   * in its own channels (`ov_session::encode_region`): the tiles of a
   * large image and exact pixel values.
   */
  fetchRegion(handle: ImageHandle, region: RegionRequest): Promise<Region>;
  /**
   * Histograms of every channel of an image of the last run, from its
   * source pixels, over a rectangle of pixels (`null`: the whole image).
   */
  imageHistogram(handle: ImageHandle, region: PixelRect | null): Promise<Histogram>;
  /**
   * The source values along a segment in pixel coordinates, one sample per
   * pixel of length (nearest pixel).
   */
  imageProfile(handle: ImageHandle, from: [number, number], to: [number, number]): Promise<Profile>;
  /** How image `a` relates to image `b` in space: what linked views follow (`ov_session::relate`). */
  /** How `a` relates to `b`; `through` chooses one pose of the last run (an `ambiguous-placement` candidate). */
  relateImages(a: ImageHandle, b: ImageHandle, through?: PlacementRef | null): Promise<ImageRelation>;
  /** Whether an image is calibrated and what can be measured physically in it. */
  imageCalibration(handle: ImageHandle): Promise<CalibrationQuery>;
  /** Exact values of pixel (x, y), one per channel (NaN: no value); `null` outside the image. */
  sampleValues(handle: ImageHandle, x: number, y: number): Promise<number[] | null>;
  /**
   * Measures a shape in pixel coordinates, in pixels and where possible in
   * `unit`: by the image's own scale, or `through` a calibrated mapping of
   * the last run (`CalibrationQuery.mappings`). Exploratory.
   */
  /** The values that are exactly a shape drawn on the image, one for each type that has one. */
  shapeValues(image: ImageHandle, shape: MeasureShape): Promise<ShapeValue[]>;
  /** What a shape of any picture is as the value of an input; what is not known of the pictures is said. */
  placeShape(subgraph: SubgraphId | null, node: string, port: string, shape: ShapeValue, from: PictureSpace, assume: Assumption | null): Promise<Carry>;
  measureImage(handle: ImageHandle, shape: MeasureShape, unit: string | null, through?: OutputRef | null): Promise<Measurement>;
  /** Keeps an image of the last run across runs, under a new handle (bounded; released with the document). */
  pinImage(handle: ImageHandle, label: string): Promise<PinnedImage>;
  unpinImage(handle: ImageHandle): Promise<void>;
  pinnedImages(): Promise<PinnedImage[]>;
  /** The nodes `nodes` of the graph `subgraph` (`null`: the workflow's), as a fragment to paste. Changes nothing. */
  copyNodes(subgraph: SubgraphId | null, nodes: NodeId[]): Promise<Fragment>;
  /**
   * The commands that paste `fragment` into a graph with fresh ids,
   * `offset` away from where its nodes were. Changes nothing: apply them
   * as one batch.
   */
  pasteCommands(subgraph: SubgraphId | null, fragment: Fragment, offset: Position): Promise<EditCommand[]>;
  /** Creates a dataset manifest (never replacing a file) and opens it. */
  newDataset(path: string, name: string): Promise<DatasetView>;
  openDataset(path: string): Promise<DatasetView>;
  closeDataset(): Promise<void>;
  getDataset(): Promise<DatasetView | null>;
  /** Applies and saves one change to the open dataset (no undo). */
  editDataset(edit: DatasetEdit): Promise<DatasetView>;
  /**
   * Runs the document's workflow once per sample of the open dataset;
   * resolves when the batch has finished or was cancelled.
   */
  runBatch(request: BatchRequest): Promise<BatchReport>;
  /** The results of the batch in progress so far; `null` when none runs. */
  batchProgress(): Promise<BatchProgress | null>;
  cancelBatch(): Promise<void>;
  pickOpenPath(): Promise<string | null>;
  pickSavePath(suggested: string | null): Promise<string | null>;
  /** A dataset manifest to open (`create`: a new file to create). */
  pickDatasetPath(create: boolean): Promise<string | null>;
  /** A folder of images to import. */
  pickFolder(): Promise<string | null>;
  /** Image files to import. */
  pickImageFiles(): Promise<string[] | null>;
  /** A small picture of a sample of the open dataset (at most `maxDimension` pixels on its longer edge). */
  fetchThumbnail(sample: string, maxDimension: number): Promise<Preview>;
  confirm(message: string, sure?: Sure): Promise<boolean>;
  /** Told when the window is to be closed and something would be lost by it; the answer closes it or not. */
  onLeaving(ask: (about: Leaving) => Promise<boolean>): void;
  /**
   * Saves output `port` of `node` from the last run as resource files
   * (ADR 0042); existing files are refused (`resource-exists`) unless
   * `overwrite`.
   */
  /** `node`: the node's path in the run, `call/0/node` inside subgraph runs (also below). */
  exportOutput(node: string, port: PortId, path: string, overwrite: boolean): Promise<ResourceInfo>;
  /**
   * Plot `index` of an output of the last run (its `OutputView.plots`, ADR 0043),
   * computed when asked for from the run's own value and bounded for display.
   */
  outputPlot(node: string, port: PortId, index: number): Promise<Plot>;
  /**
   * A bounded look into a tensor output of the last run (ADR 0056): leading
   * axes fixed at `index`, statistics of the rest and at most `limit`
   * (≤ 4096) elements from `offset`. Computed when asked for.
   */
  tensorWindow(node: string, port: PortId, index: number[], offset: number, limit: number): Promise<TensorWindow>;
  /** A two-axis selection of a tensor output as block means of at most `maxSide` cells a side (ADR 0059). */
  tensorFeatureMap(node: string, port: PortId, index: number[], maxSide: number): Promise<FeatureMap>;
  /** Reads and checks a resource file. */
  inspectResource(path: string): Promise<ResourceInfo>;
  /** The commands that reference a resource file from the document (not applied). */
  referenceResource(path: string): Promise<ResourceReference>;
  /** What creating a resource of `format` from `source` with `options` gives (ADR 0057); nothing is written. */
  previewResource(format: string, source: string, options: Record<string, unknown>): Promise<ResourceSummary>;
  /** Creates a resource from a source file and saves it; existing files are refused (`resource-exists`) unless `overwrite`. */
  createResource(source: string, options: Record<string, unknown>, path: string, overwrite: boolean): Promise<ResourceInfo>;
  /**
   * Writes the starter workflow of a resource file to `to` (ADR 0058) and
   * returns its path; an existing workflow is refused (`workflow-exists`)
   * unless `overwrite`.
   */
  createStarter(resource: string, to: string, overwrite: boolean): Promise<string>;
  /** The resource files the document's loader nodes read, checked now. */
  resourceUses(): Promise<ResourceUse[]>;
  /** The commands that make a loader node read another resource file (not applied). */
  replaceResource(subgraph: SubgraphId | null, node: NodeId, path: string): Promise<ResourceReference>;
  /** A source file to create a resource from, of one of the given suffixes (none: any file). */
  pickSourcePath(suffixes: string[]): Promise<string | null>;
  /** Where to save resource files of a format (its file suffix, `.ovpattern.json`). */
  pickResourceSavePath(suggested: string, suffix: string): Promise<string | null>;
  /** A resource file to use, of one of the given suffixes. */
  pickResourcePath(suffixes: string[]): Promise<string | null>;
  /**
   * Whether the read-only test interface is installed (`viewer/probe.ts`):
   * true only in a debug build started for the end-to-end scenarios.
   */
  testInterface(): Promise<boolean>;
}

/** A structured failure reported by the backend. */
export class BackendError extends Error {
  readonly kind: string;
  readonly diagnostics: Diagnostic[];

  constructor(view: ErrorView) {
    super(view.message);
    this.name = 'BackendError';
    this.kind = view.kind;
    this.diagnostics = view.diagnostics;
  }
}

function isErrorView(value: unknown): value is ErrorView {
  return (
    typeof value === 'object' &&
    value !== null &&
    typeof (value as ErrorView).kind === 'string' &&
    typeof (value as ErrorView).message === 'string'
  );
}

/** Normalises anything thrown across the boundary into a `BackendError`. */
export function toBackendError(error: unknown): BackendError {
  if (error instanceof BackendError) return error;
  if (isErrorView(error)) {
    return new BackendError({ ...error, diagnostics: error.diagnostics ?? [] });
  }
  const message = error instanceof Error ? error.message : String(error);
  return new BackendError({ kind: 'internal', message, diagnostics: [] });
}
