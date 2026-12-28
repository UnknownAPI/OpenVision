// A test double for the backend boundary. It answers with the fixtures in
// ./fixtures, which are generated from the real backend
// (crates/ov-cli/tests/frontend_fixtures.rs), and records every call.

import type { Leaving } from '$lib/shell/confirm.svelte';
import type { Conversion } from '$lib/bindings/Conversion';
import type { Reach } from '$lib/bindings/Reach';
import type { Size } from '$lib/bindings/Size';
import type { WireEnd } from '$lib/bindings/WireEnd';
import type { Copied } from '$lib/bindings/Copied';
import type { LearningPage } from '$lib/bindings/LearningPage';
import type { LearningView } from '$lib/bindings/LearningView';
import type { Request as WorkbenchRequest } from '$lib/bindings/workbench/Request';
import learning from './fixtures/learning-answers.json';
import type { TaskRecord } from '$lib/bindings/tasks/TaskRecord';
import type { Affine2 } from '$lib/bindings/Affine2';
import type { OutputRef } from '$lib/bindings/OutputRef';
import type { CalibrationQuery } from '$lib/bindings/CalibrationQuery';
import type { Plot } from '$lib/bindings/Plot';
import type { FeatureMap } from '$lib/bindings/FeatureMap';
import type { TensorWindow } from '$lib/bindings/TensorWindow';
import type { ImageRelation } from '$lib/bindings/ImageRelation';
import type { PlacementRef } from '$lib/bindings/PlacementRef';
import type { Assumption } from '$lib/bindings/Assumption';
import type { Carry } from '$lib/bindings/Carry';
import type { PictureSpace } from '$lib/bindings/PictureSpace';
import type { ShapeValue } from '$lib/bindings/ShapeValue';
import type { MeasureShape } from '$lib/bindings/MeasureShape';
import type { Measurement } from '$lib/bindings/Measurement';
import { compose, inverse, meanScale } from '$lib/viewer/affine';
import { readFileSync } from 'node:fs';
import type { CanvasComment } from '$lib/bindings/CanvasComment';
import { resolve } from 'node:path';
import type { Breakpoint } from '$lib/bindings/Breakpoint';
import type { DebugSettings } from '$lib/bindings/DebugSettings';
import type { Patch } from '$lib/bindings/data/Patch';
import type { PreviewRequest } from '$lib/bindings/PreviewRequest';
import type { LastChange } from '$lib/bindings/LastChange';
import type { PreviewView } from '$lib/bindings/PreviewView';
import type { WatchView } from '$lib/bindings/WatchView';
import type { ExpressionAnswer } from '$lib/bindings/ExpressionAnswer';
import type { Answers as WorkbenchAnswers } from '$lib/bindings/workbench/Answers';
import type { DemonstrationShown, WorkbenchAsk, WorkbenchOp } from '$lib/backend/api';
import type { DebugCommand } from '$lib/bindings/DebugCommand';
import type { PauseView } from '$lib/bindings/PauseView';
import { BackendError, type Backend } from '$lib/backend/api';
import type { Diagnostic } from '$lib/bindings/Diagnostic';
import type { NodeId } from '$lib/bindings/NodeId';
import type { PortId } from '$lib/bindings/PortId';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import type { ResourceReference } from '$lib/bindings/ResourceReference';
import type { ResourceSummary } from '$lib/bindings/ResourceSummary';
import type { ResourceUse } from '$lib/bindings/ResourceUse';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import { decodePreview, decodeRegion, encodeRegion, type Preview, type Region, type RegionRequest } from '$lib/backend/preview';
import type { BatchProgress } from '$lib/bindings/BatchProgress';
import type { BatchReport } from '$lib/bindings/BatchReport';
import type { BatchRequest } from '$lib/bindings/BatchRequest';
import type { DatasetEdit } from '$lib/bindings/DatasetEdit';
import type { DatasetView } from '$lib/bindings/DatasetView';
import type { Outcome } from '$lib/bindings/Outcome';
import type { SampleResult } from '$lib/bindings/SampleResult';
import type { Catalog } from '$lib/bindings/Catalog';
import type { DiskStatus } from '$lib/bindings/DiskStatus';
import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { ExpressionCheck } from '$lib/bindings/ExpressionCheck';
import type { InsertionOffer } from '$lib/bindings/InsertionOffer';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { ExpressionTarget } from '$lib/bindings/ExpressionTarget';
import type { Fragment } from '$lib/bindings/Fragment';
import type { NodeGroup } from '$lib/bindings/NodeGroup';
import type { NodeInstance } from '$lib/bindings/NodeInstance';
import type { Position } from '$lib/bindings/Position';
import type { Histogram } from '$lib/bindings/Histogram';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import type { PinnedImage } from '$lib/bindings/PinnedImage';
import type { PixelRect } from '$lib/bindings/PixelRect';
import type { Profile } from '$lib/bindings/Profile';
import type { Literal } from '$lib/bindings/Literal';
import type { Overlay } from '$lib/bindings/Overlay';
import type { Placement } from '$lib/bindings/Placement';
import type { PlacementCandidate } from '$lib/bindings/PlacementCandidate';
import type { Type } from '$lib/bindings/Type';
import type { PortRef } from '$lib/bindings/PortRef';
import type { RunProgressView } from '$lib/bindings/RunProgressView';
import type { RunView } from '$lib/bindings/RunView';
import { runImages } from '$lib/viewer/overlays';
import branchesDocumentJson from './fixtures/branches-document.json';
import branchesRunJson from './fixtures/branches-run.json';
import componentsDocumentJson from './fixtures/components-document.json';
import componentsFailedRunJson from './fixtures/components-failed-run.json';
import componentsRunJson from './fixtures/components-run.json';
import loopsDocumentJson from './fixtures/loops-document.json';
import loopsRunJson from './fixtures/loops-run.json';
import effectsDocumentJson from './fixtures/effects-document.json';
import effectsRunJson from './fixtures/effects-run.json';
import brokenDocumentJson from './fixtures/broken-document.json';
import catalogJson from './fixtures/catalog.json';
import dimensionalDocumentJson from './fixtures/dimensional-document.json';
import dimensionalRunJson from './fixtures/dimensional-run.json';
import documentJson from './fixtures/document.json';
import subgraphsBrokenDocumentJson from './fixtures/subgraphs-broken-document.json';
import subgraphsDocumentJson from './fixtures/subgraphs-document.json';
import subgraphsRunJson from './fixtures/subgraphs-run.json';
import expressionChecksJson from './fixtures/expression-checks.json';
import expressionsDocumentJson from './fixtures/expressions-document.json';
import documentChangesJson from './fixtures/document-changes.json';
import lastChangeJson from './fixtures/last-change.json';
import previewExactJson from './fixtures/preview-exact.json';
import insertionOfferJson from './fixtures/insertion-offer.json';
import emptyDocumentJson from './fixtures/empty-document.json';
import failedRunJson from './fixtures/failed-run.json';
import runJson from './fixtures/run.json';
import spatialDocumentJson from './fixtures/spatial-document.json';
import spatialHandlesJson from './fixtures/spatial-handles.json';
import spatialRunJson from './fixtures/spatial-run.json';
import variablesDocumentJson from './fixtures/variables-document.json';

import { FakeData } from './fake-data';
import { FakeStudio } from './fake-studio';

const clone = <T>(value: unknown): T => structuredClone(value) as T;

export const fixtures = {
  catalog: () => clone<Catalog>(catalogJson),
  document: () => clone<DocumentState>(documentJson),
  /** An Invert taken to the foreground-ratio example. */
  /** Three edits of that example. */
  documentChanges: () => clone<DocumentChanges>(documentChangesJson),
  /** The change that led to `run`: the threshold was 250, and an input gives it now. */
  lastChange: () => clone<LastChange>(lastChangeJson),
  /** A look at `document` with a threshold of 250, compared with `run`. */
  previewExact: () => clone<PreviewView>(previewExactJson),
  insertionOffer: () => clone<InsertionOffer>(insertionOfferJson),
  emptyDocument: () => clone<DocumentState>(emptyDocumentJson),
  brokenDocument: () => clone<DocumentState>(brokenDocumentJson),
  variablesDocument: () => clone<DocumentState>(variablesDocumentJson),
  /** Expression bindings on a port and a variable, one of them wrong. */
  expressionsDocument: () => clone<DocumentState>(expressionsDocumentJson),
  /** What the backend answered for a few drafts in `expressionsDocument`. */
  expressionChecks: () =>
    clone<{ target: ExpressionTarget; text: string; result: ExpressionCheck }[]>(expressionChecksJson),
  /** The dimensional-inspection example: structures, an enum, a list, an opaque value. */
  dimensionalDocument: () => clone<DocumentState>(dimensionalDocumentJson),
  dimensionalRun: () => clone<RunView>(dimensionalRunJson),
  /** An `if` and a `match` over two subgraphs, and a run of them. */
  branchesDocument: () => clone<DocumentState>(branchesDocumentJson),
  branchesRun: () => clone<RunView>(branchesRunJson),
  /** The component-inspection example: calls inside iterations, a `try`, a `match`. */
  componentsDocument: () => clone<DocumentState>(componentsDocumentJson),
  componentsRun: () => clone<RunView>(componentsRunJson),
  /** The same with a width that is not a measurement: the second iteration fails. */
  componentsFailedRun: () => clone<RunView>(componentsFailedRunJson),
  loopsDocument: () => clone<DocumentState>(loopsDocumentJson),
  loopsRun: () => clone<RunView>(loopsRunJson),
  effectsDocument: () => clone<DocumentState>(effectsDocumentJson),
  effectsRun: () => clone<RunView>(effectsRunJson),
  /** A subgraph, two calls of it, and a problem inside the subgraph. */
  subgraphsDocument: () => clone<DocumentState>(subgraphsDocumentJson),
  subgraphsBrokenDocument: () => clone<DocumentState>(subgraphsBrokenDocumentJson),
  subgraphsRun: () => clone<RunView>(subgraphsRunJson),
  run: () => clone<RunView>(runJson),
  /** Geometry constants, a value in another frame, an image and overlays in a subgraph run. */
  spatialDocument: () => clone<DocumentState>(spatialDocumentJson),
  spatialRun: () => clone<RunView>(spatialRunJson),
  /** What the backend answers while the rectangle of `box` is dragged by its corner. */
  spatialHandles: () =>
    clone<{
      type: Type;
      literal: Literal;
      overlays: Overlay[];
      handle: string;
      x: number;
      y: number;
      moved: Literal;
      moved_overlays: Overlay[];
    }>(spatialHandlesJson),
  failedRun: () => clone<RunView>(failedRunJson),
  /** The encoded preview of the first image of `run`, as served by the app. */
  previewBytes: (): ArrayBuffer => {
    // Vitest runs with the package directory as the working directory.
    const bytes = readFileSync(resolve(process.cwd(), 'src/test/fixtures/preview.bin'));
    return bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength) as ArrayBuffer;
  },
};

export type Call = [method: string, ...args: unknown[]];

export class FakeBackend implements Backend {
  studio = new FakeStudio();
  data = new FakeData();

  calls: Call[] = [];
  catalog = fixtures.catalog();
  /** Returned by every operation that yields a document. Tests may replace it. */
  doc: DocumentState = fixtures.document();
  run: RunView | null = null;
  /** The run produced by `runWorkflow`. */
  nextRun: RunView = fixtures.run();
  /** When set, the named method rejects with this value once. */
  failures = new Map<string, unknown>();
  openPath: string | null = 'picked.ovflow.json';
  savePath: string | null = 'saved.ovflow.json';
  confirmAnswer = true;
  /** Lets a test change the document in response to an edit. */
  onEdit: ((doc: DocumentState, command: unknown) => void) | null = null;

  /** The other open documents, each with a state of its own. */
  others = new Map<number, FakeBackend>();
  #nextDocument = 1;
  documents: Backend['documents'] = {
    list: () => Promise.resolve([0, ...this.others.keys()]),
    add: () =>
      this.#answer('addDocument', [], () => {
        const other = new FakeBackend();
        other.doc = fixtures.emptyDocument();
        other.catalog = this.catalog;
        // One record of calls for the window, whichever document they were for.
        other.calls = this.calls;
        other.failures = this.failures;
        other.openDocument = (path) => other.#answer('openDocument', [path], () => (other.doc = { ...fixtures.document(), path }));
        this.others.set(this.#nextDocument, other);
        return this.#nextDocument++;
      }),
    of: (path) => Promise.resolve([[0, this] as const, ...this.others].find(([, backend]) => backend.doc.path === path)?.[0] ?? null),
    close: (id) => this.#answer('closeDocument', [id], () => this.others.delete(id)),
    openExperiment: async (file) => {
      const open = [...this.others].find(([, other]) => other.experimentFile === file);
      if (open) return open[0];
      const id = await this.documents.add();
      const copy = this.others.get(id)!;
      copy.experimentFile = file;
      copy.doc = { ...fixtures.document(), path: null };
      this.calls.push(['openExperiment', file]);
      return id;
    },
    at: (id) => this.others.get(id) ?? this,
  };
  /** The experiment file this document is the copy of. */
  experimentFile: string | null = null;
  documentExperiment = () => Promise.resolve(this.experimentFile);
  keepExperimentCopy = () => this.#answer('keepExperimentCopy', [this.experimentFile], () => (this.doc = { ...this.doc, dirty: false, layout_dirty: false }));
  /** What `evaluateExpression` answers, by the expression. */
  typed = new Map<string, ExpressionAnswer>();
  evaluateExpression = (text: string) =>
    this.#answer('evaluateExpression', [text], () => this.typed.get(text.trim()) ?? { expression: text.trim(), revision: null, ty: null, value: null, problem: { code: 'no-run', message: 'there are no values yet: run the workflow first', start: null, end: null, line: null, column: null } });

  #answer<T>(method: string, args: unknown[], value: () => T): Promise<T> {
    this.calls.push([method, ...args]);
    if (this.failures.has(method)) {
      const failure = this.failures.get(method);
      this.failures.delete(method);
      return Promise.reject(failure);
    }
    // As over IPC, a failure is a rejected promise, never a throw.
    try {
      return Promise.resolve(value());
    } catch (error) {
      return Promise.reject(error);
    }
  }

  callsTo(method: string): unknown[][] {
    return this.calls.filter(([name]) => name === method).map(([, ...args]) => args);
  }

  getCatalog = () => this.#answer('getCatalog', [], () => this.catalog);
  getDocument = () => this.#answer('getDocument', [], () => this.doc);
  newDocument = () => this.#answer('newDocument', [], () => (this.doc = fixtures.emptyDocument()));
  openDocument = (path: string) => this.#answer('openDocument', [path], () => this.doc);
  newFromTemplate = (template: string, target: string) =>
    this.#answer('newFromTemplate', [template, target], () => (this.doc = { ...this.doc, path: target, dirty: false }));
  /** What `diskStatus` answers: tests set `modified` to simulate another program. */
  disk: DiskStatus = { status: 'unchanged' };
  /** The file's version `reloadDocument` shows; by default the document itself. */
  onDisk: DocumentState | null = null;
  saveDocument = (path: string | null, overwrite = false) =>
    this.#answer('saveDocument', overwrite ? [path, overwrite] : [path], () => {
      if (path === null && !overwrite && this.disk.status === 'modified') {
        throw {
          kind: 'externally_modified',
          message: `${this.doc.path} was changed by another program since it was opened or saved here; reload it, or overwrite it explicitly`,
          diagnostics: [],
        };
      }
      this.disk = { status: 'unchanged' };
      return (this.doc = { ...this.doc, path: path ?? this.doc.path, dirty: false, layout_dirty: false });
    });
  diskStatus = () => this.#answer('diskStatus', [], () => this.disk);
  reloadDocument = () =>
    this.#answer('reloadDocument', [], () => {
      const next = structuredClone(this.onDisk ?? this.doc);
      next.revision = this.doc.revision + 1;
      next.dirty = false;
      next.can_undo = true;
      this.disk = { status: 'unchanged' };
      return (this.doc = next);
    });
  applyEdit = (command: unknown, expectedRevision: number | null) =>
    this.#answer('applyEdit', [command, expectedRevision], () => {
      if (expectedRevision !== null && expectedRevision !== this.doc.revision) {
        throw {
          kind: 'stale_revision',
          message: `the document is at revision ${this.doc.revision}, not ${expectedRevision}: it changed since it was read`,
          diagnostics: [],
        };
      }
      const next = structuredClone(this.doc);
      next.results_revision = next.revision += 1;
      // Which nodes a change reaches is the backend's to know: here, every one.
      if (this.run) next.waiting = Object.keys(next.workflow.nodes);
      next.dirty = true;
      next.can_undo = true;
      this.onEdit?.(next, command);
      return (this.doc = next);
    });
  applyEdits = (commands: unknown[], expectedRevision: number | null) =>
    this.#answer('applyEdits', [commands, expectedRevision], () => {
      if (expectedRevision !== null && expectedRevision !== this.doc.revision) {
        throw {
          kind: 'stale_revision',
          message: `the document is at revision ${this.doc.revision}, not ${expectedRevision}: it changed since it was read`,
          diagnostics: [],
        };
      }
      const next = structuredClone(this.doc);
      next.results_revision = next.revision += 1;
      // Which nodes a change reaches is the backend's to know: here, every one.
      if (this.run) next.waiting = Object.keys(next.workflow.nodes);
      next.dirty = true;
      next.can_undo = true;
      for (const command of commands) this.onEdit?.(next, command);
      return (this.doc = next);
    });
  /** What `insertionOffer` answers: by default the node belongs to nothing here. Tests may replace it. */
  offer: ((command: EditCommand) => InsertionOffer) | null = null;
  insertionOffer = (command: EditCommand) =>
    this.#answer('insertionOffer', [command], (): InsertionOffer => {
      if (this.offer) return this.offer(command);
      const inner = command.op === 'within' ? command.command : command;
      const type = inner.op === 'add_node' ? inner.node_type : 'core.call';
      const definition = this.catalog.nodes.find((n) => n.definition.id === type)?.definition ?? { ...this.catalog.nodes[0]!.definition, id: type, inputs: [], outputs: [] };
      return { node: `${type.split('.').at(-1)}_new`, definition, inputs: {}, outputs: {}, connections: [] };
    });
  /** What `documentChanges` answers: nothing by default. */
  differs: DocumentChanges | null = null;
  documentChanges = (other: string | null) =>
    this.#answer('documentChanges', [other], (): DocumentChanges => this.differs ?? { revision: this.doc.revision, same_meaning: true, layout_differs: false, changes: [], impact: { nodes: [], outputs: [], functions: [], resources: [] }, graphs: [] });
  /** What `followers` answers, by node. */
  after: Record<string, string[]> = {};
  followers = (subgraph: string | null, node: string) => this.#answer('followers', [subgraph, node], () => this.after[node] ?? []);
  /** What `wireEnds`, `conversions` and `reach` answer. Tests may replace it. */
  ends: WireEnd[] = [];
  between: Conversion[] = [];
  reaches: Record<string, Reach> = {};
  wireEnds = (...asked: [string | null, string, string, string]) => this.#answer('wireEnds', asked, () => this.ends);
  conversions = (...asked: [string | null, PortRef, PortRef]) => this.#answer('conversions', asked, () => this.between);
  reach = (subgraph: string | null, node: string) => this.#answer('reach', [subgraph, node], () => this.reaches[node] ?? { reads: [], read_by: [] });
  /** Puts them in one row. */
  arrangement = (subgraph: string | null, sizes: Record<string, Size>) =>
    this.#answer('arrangement', [subgraph, sizes], () => Object.fromEntries(Object.keys(sizes).map((id, i) => [id, { x: i * 320, y: 0 }])));
  applyEditsMoving = (commands: EditCommand[], expectedRevision: number | null, subgraph: string | null, moves: Record<string, Position>) => {
    this.calls.push(['applyEditsMoving', commands, expectedRevision, subgraph, moves]);
    return this.applyEdits(commands, expectedRevision).then((doc) => {
      const next = structuredClone(doc);
      for (const [node, position] of Object.entries(moves)) if (next.layout.nodes[node]) Object.assign(next.layout.nodes[node], position);
      return (this.doc = next);
    });
  };
  /** What `connectionCandidates` answers. Tests may replace it. */
  candidates: PortRef[] = [];
  connectionCandidates = (subgraph: string | null, node: string, port: string, direction: string) =>
    this.#answer('connectionCandidates', [subgraph, node, port, direction], () => this.candidates);
  /** Answers recorded from the real backend; anything else has no type and no problems. */
  checks = fixtures.expressionChecks();
  checkExpression = (subgraph: string | null, target: ExpressionTarget, text: string) =>
    this.#answer('checkExpression', [subgraph, target, text], (): ExpressionCheck => {
      const key = JSON.stringify(target);
      const known = this.checks.find((check) => check.text === text && JSON.stringify(check.target) === key);
      return known?.result ?? { valid: true, ty: null, expected: null, problems: [], variables: [], inputs: [], nodes: [] };
    });
  /** Overlays of constants, by the JSON of the literal. Tests may add answers. */
  overlays = new Map<string, Overlay[]>();
  /** Moved constants, by the JSON of `[literal, handle]`. Tests may add answers. */
  moves = new Map<string, Literal>();
  /** Overlays of constants drawn through a placement, by the JSON of `[literal, placement]`. */
  placedOverlays = new Map<string, Overlay[]>();
  literalOverlays = (type: Type, literal: Literal, placement: Placement | null = null) =>
    this.#answer('literalOverlays', [type, literal, placement], () =>
      placement === null
        ? (this.overlays.get(JSON.stringify(literal)) ?? [])
        : (this.placedOverlays.get(JSON.stringify([literal, placement])) ?? []),
    );
  /** Places points, circles, polylines and labels like `Placement::place` (a similarity). */
  placeOverlays = (overlays: Overlay[], placement: Placement) =>
    this.#answer('placeOverlays', [overlays, placement], () => {
      const { x, y, angle, scale } = placement;
      const [c, s] = [Math.cos(angle), Math.sin(angle)];
      const at = (px: number, py: number): [number, number] => [scale * (c * px - s * py) + x, scale * (s * px + c * py) + y];
      return overlays.map((overlay) => ({
        ...overlay,
        frame: placement.to,
        shapes: overlay.shapes.map((shape) => {
          if (shape.kind === 'polyline') return { ...shape, points: shape.points.map(([px, py]) => at(px, py)) };
          if (shape.kind === 'point' || shape.kind === 'label' || shape.kind === 'circle') {
            const [px, py] = at(shape.x, shape.y);
            return shape.kind === 'circle' ? { ...shape, x: px, y: py, radius: shape.radius * scale } : { ...shape, x: px, y: py };
          }
          return shape;
        }),
        handles: [],
      }));
    });
  /** What `placementsFor` answers, by frame. */
  placements = new Map<string, PlacementCandidate[]>();
  placementsFor = (image: number, frame: string) =>
    this.#answer('placementsFor', [image, frame], () => this.placements.get(frame) ?? []);
  moveHandle = (type: Type, literal: Literal, handle: string, x: number, y: number, placement: Placement | null = null) =>
    this.#answer('moveHandle', [type, literal, handle, x, y, placement], () => {
      const moved = this.moves.get(JSON.stringify([literal, handle]));
      if (moved === undefined) throw { kind: 'overlay', message: `no answer for handle ${handle}`, diagnostics: [] };
      return moved;
    });
  /** What `moveShape` and `removeHandle` answer; by default the value as it was. */
  shift: ((literal: Literal, from: [number, number], to: [number, number]) => Literal) | null = null;
  moveShape = (type: Type, literal: Literal, from: [number, number], to: [number, number], placement: Placement | null = null) =>
    this.#answer('moveShape', [type, literal, from, to, placement], () => this.shift?.(literal, from, to) ?? literal);
  without: ((literal: Literal, handle: string) => Literal) | null = null;
  removeHandle = (type: Type, literal: Literal, handle: string) =>
    this.#answer('removeHandle', [type, literal, handle], () => this.without?.(literal, handle) ?? literal);
  /** What `createGeometry` answers: by default a rectangle spanning the first two points. */
  create: ((type: Type, frame: string, points: [number, number][]) => Literal) | null = null;
  createGeometry = (type: Type, frame: string, points: [number, number][], placement: Placement | null = null) =>
    this.#answer('createGeometry', [type, frame, points, placement], () => {
      if (this.create) return this.create(type, frame, points);
      const [[ax, ay] = [0, 0], [bx, by] = [0, 0]] = points;
      return {
        center: { x: (ax + bx) / 2, y: (ay + by) / 2, frame },
        width: Math.abs(bx - ax),
        height: Math.abs(by - ay),
      } as Literal;
    });
  undo = () => this.#answer('undo', [], () => this.doc);
  redo = () => this.#answer('redo', [], () => this.doc);
  updateLayout = (update: unknown) =>
    this.#answer('updateLayout', [update], () => {
      const next = { ...this.doc, layout: structuredClone(this.doc.layout), layout_dirty: true };
      // Groups are kept, so that what the canvas draws from them can be tested.
      let u = update as { op: string; subgraph?: string; update?: unknown; id?: string; group?: NodeGroup | null; comment?: CanvasComment | null };
      let groups = (next.layout.groups ??= {});
      let comments = (next.layout.comments ??= {});
      if (u.op === 'within' && u.subgraph) {
        const graph = ((next.layout.subgraphs ??= {})[u.subgraph] ??= { viewport: { x: 0, y: 0, zoom: 1 }, nodes: {} });
        groups = graph.groups ??= {};
        comments = graph.comments ??= {};
        u = u.update as typeof u;
      }
      if (u.op === 'set_run_input' || u.op === 'set_run_variable') next.inputs_revision += 1;
      if (u.op === 'set_group' && u.id !== undefined) {
        if (u.group) groups[u.id] = u.group;
        else delete groups[u.id];
      }
      if (u.op === 'set_comment' && u.id !== undefined) {
        if (u.comment && u.comment.text.trim()) comments[u.id] = u.comment;
        else delete comments[u.id];
      }
      return (this.doc = next);
    });
  /** When set, `runWorkflow` waits for it before answering. */
  runGate: Promise<void> | null = null;
  runWorkflow = (reuse = false) => this.#answer('runWorkflow', reuse ? [true] : [], () => this.#runOnce()).then((run) => run);
  async #runOnce(): Promise<RunView> {
    const revision = this.doc.revision;
    const inputs_revision = this.doc.inputs_revision;
    const begun = ++this.#runsBegun;
    if (this.runGate) await this.runGate;
    // As the backend: a run begun before the latest one is never stored.
    if (begun !== this.#runsBegun) throw { kind: 'superseded', message: 'a newer run replaced this run', diagnostics: [] };
    return (this.run = { ...this.nextRun, revision, inputs_revision });
  }
  #runsBegun = 0;
  /** Pauses a debug run goes through, in order; each command moves on to the next. */
  pauses: PauseView[] = [];
  /** Where the fake debug run waits. */
  pausedAt: PauseView | null = null;
  #resume: (() => void) | null = null;
  debugWorkflow = (settings: DebugSettings, runTo: Breakpoint | null = null) =>
    this.#answer('debugWorkflow', [settings, runTo], () => this.#debugOnce()).then((run) => run);
  async #debugOnce(): Promise<RunView> {
    this.pausedAt = this.pauses.shift() ?? null;
    if (this.pausedAt) await new Promise<void>((resolve) => (this.#resume = resolve));
    return this.#runOnce();
  }
  debugState = () => this.#answer('debugState', [], () => this.pausedAt);
  debugCommand = (command: DebugCommand) =>
    this.#answer('debugCommand', [command], () => {
      if (command === 'pause') return true;
      if (!this.pausedAt) return false;
      this.pausedAt = command === 'continue' ? null : (this.pauses.shift() ?? null);
      if (!this.pausedAt) {
        this.pauses = [];
        this.#resume?.();
        this.#resume = null;
      }
      return true;
    });
  setDebugSettings = (settings: DebugSettings) => this.#answer('setDebugSettings', [settings], () => undefined);
  /** What `debugEvaluate` answers, by the expression. */
  expressions = new Map<string, WatchView>();
  debugEvaluate = (text: string) => this.#answer('debugEvaluate', [text], () => this.expressions.get(text) ?? { expression: text, depth: 0, problem: 'unknown name' });
  /** What `preview` answers; without it a node has no preview. Tests may hold an answer back. */
  onPreview: ((request: PreviewRequest) => PreviewView | Promise<PreviewView>) | null = null;
  preview = (request: PreviewRequest) =>
    this.#answer('preview', [request], () => {
      if (!this.onPreview) throw { kind: 'preview', message: 'nothing to show', diagnostics: [] };
      return this.onPreview(request);
    }).then((view) => view);
  cancelPreview = () => this.#answer('cancelPreview', [], () => undefined);
  /** What `lastChange` answers. Tests may hold an answer back. */
  onLastChange: (() => LastChange | null | Promise<LastChange | null>) | null = null;
  lastChange = () => this.#answer('lastChange', [], () => this.onLastChange?.() ?? null).then((change) => change);
  applyPatch = (patch: Patch) => this.#answer('applyPatch', [patch], () => (this.doc = { ...this.doc, revision: this.doc.revision + 1, dirty: true, can_undo: true }));
  /** Answers of the operations on files, of a profile and of a recording. */
  files: Partial<WorkbenchAnswers> = { tasks: { tasks: [], active: 0, waiting: 0 } };
  profileWorkflow = () => this.#answer('profileWorkflow', [], () => this.files.profile!);
  learning = learning as unknown as { list: LearningPage; nodes: LearningPage; pages: Record<string, LearningView> };
  /** Steps of a tutorial that hold, and what the document must be for them in a test. */
  reached: () => boolean[] = () => [];
  stepsReached = (id: string, shown: string | null) => this.#answer('stepsReached', [id, shown], () => this.reached());
  example: Copied = { folder: 'C:/learning/first', open: 'C:/learning/first/first_inspection.ovflow.json', written: [], kept: [] };
  beginExample = (id: string, fresh: boolean) => this.#answer('beginExample', [id, fresh], () => this.example);
  demonstrate = (id: string, value: number): Promise<DemonstrationShown> =>
    this.#answer('demonstrate', [id, value], () => {
      const image = { width: 4, height: 4, handle: 1 } as ImageInfo;
      return { before: image, after: image, values: { regions: String(value) } };
    });
  fetchLearning = (handle: number, max: number): Promise<Preview> => this.#answer('fetchLearning', [handle, max], () => decodePreview(fixtures.previewBytes()));
  windowWork: TaskRecord[] = [];
  windowTasks = () => Promise.resolve(this.windowWork);
  cancelWindowTask = (task: string) => this.#answer('cancelWindowTask', [task], () => this.windowWork.find((t) => t.id === task)!);
  setAside = (name: string, to: string) => this.#answer('setAside', [name, to], () => this.files.experiment!);
  recordWorkflow = (to: string) => this.#answer('recordWorkflow', [to], () => this.files.record!);
  workbench = <O extends WorkbenchOp>(request: WorkbenchAsk<O>): Promise<WorkbenchAnswers[O]> =>
    this.#answer('workbench', [request], () => {
      const asked = request as unknown as WorkbenchRequest;
      if (asked.op === 'learn') {
        const words = (asked.text ?? '').toLowerCase();
        const among = asked.kind === 'node' ? this.learning.nodes.found : this.learning.list.found;
        const all = among.filter((f) => `${f.title} ${f.summary}`.toLowerCase().includes(words) && (!asked.kind || f.kind === asked.kind));
        return { found: all, total: all.length } as unknown as WorkbenchAnswers[O];
      }
      if (asked.op === 'learn_about') {
        const page = this.learning.pages[asked.id];
        if (!page) throw { kind: 'unknown-learning-entry', message: `nothing explains ${asked.id}`, diagnostics: [] };
        return page as unknown as WorkbenchAnswers[O];
      }
      const answer = this.files[request.op as O];
      if (answer === undefined) throw { kind: 'not-in-the-fixtures', message: request.op, diagnostics: [] };
      return answer as WorkbenchAnswers[O];
    });
  /** As the backend: moves on to the next pause (the one at the target, in a test). */
  debugRunTo = (target: Breakpoint) =>
    this.#answer('debugRunTo', [target], () => {
      if (!this.#resume) return false;
      this.pausedAt = this.pauses.shift() ?? null;
      if (!this.pausedAt) {
        this.#resume?.();
        this.#resume = null;
      }
      return true;
    });
  cancelRun = () =>
    this.#answer('cancelRun', [], () => {
      // Cancellation ends a pause.
      this.pausedAt = null;
      this.pauses = [];
      this.#resume?.();
      this.#resume = null;
    });
  /** What `runProgress` answers. */
  progress: RunProgressView | null = null;
  runProgress = () => Promise.resolve(this.progress);
  getLastRun = () => this.#answer('getLastRun', [], () => this.run);
  fetchPreview = (handle: number, maxDimension?: number): Promise<Preview> =>
    this.#answer('fetchPreview', [handle, maxDimension], () => decodePreview(fixtures.previewBytes()));
  /**
   * A region cut from the preview fixture (a real backend preview of the
   * example image), sampled every 2^level pixels, in four channels.
   */
  fetchRegion = (handle: number, request: RegionRequest): Promise<Region> =>
    this.#answer('fetchRegion', [handle, request], () => {
      const preview = decodePreview(fixtures.previewBytes());
      const step = 2 ** request.level;
      const width = Math.min(request.width, preview.width - request.x);
      const height = Math.min(request.height, preview.height - request.y);
      if (request.x >= preview.width || request.y >= preview.height || width <= 0 || height <= 0) {
        throw { kind: 'image_request', message: 'the region is outside the image', diagnostics: [] };
      }
      const outWidth = Math.ceil(width / step);
      const outHeight = Math.ceil(height / step);
      const data = new Uint8Array(outWidth * outHeight * 4);
      for (let row = 0; row < outHeight; row++) {
        for (let column = 0; column < outWidth; column++) {
          const source = ((request.y + row * step) * preview.width + request.x + column * step) * 4;
          data.set(preview.pixels.subarray(source, source + 4), (row * outWidth + column) * 4);
        }
      }
      const header = { ...request, width, height, outWidth, outHeight, channels: 4 as const, sourceWidth: preview.sourceWidth, sourceHeight: preview.sourceHeight };
      return decodeRegion(encodeRegion(header, data));
    });
  /**
   * A histogram of the preview fixture's red channel as `I` (the fixture
   * is a grey image), over the clipped rectangle.
   */
  imageHistogram = (handle: number, region: PixelRect | null): Promise<Histogram> =>
    this.#answer('imageHistogram', [handle, region], () => {
      const preview = decodePreview(fixtures.previewBytes());
      const r = region ?? { x: 0, y: 0, width: preview.width, height: preview.height };
      const width = Math.min(r.width, preview.width - r.x);
      const height = Math.min(r.height, preview.height - r.y);
      if (width <= 0 || height <= 0) throw { kind: 'analysis', message: 'the rectangle is empty', diagnostics: [] };
      const bins = new Array<number>(256).fill(0);
      for (let y = r.y; y < r.y + height; y++) for (let x = r.x; x < r.x + width; x++) bins[preview.pixels[(y * preview.width + x) * 4] ?? 0]! += 1;
      const pixels = width * height;
      const mean = bins.reduce((sum, n, v) => sum + n * v, 0) / pixels;
      const std_dev = Math.sqrt(bins.reduce((sum, n, v) => sum + n * (v - mean) ** 2, 0) / pixels);
      const min = bins.findIndex((n) => n > 0);
      const max = 255 - [...bins].reverse().findIndex((n) => n > 0);
      return { region: { x: r.x, y: r.y, width, height }, pixels, channels: [{ name: 'I', bins, min, max, mean, std_dev }] };
    });
  /** Samples of the preview fixture's red channel along the segment, one per pixel of length. */
  imageProfile = (handle: number, from: [number, number], to: [number, number]): Promise<Profile> =>
    this.#answer('imageProfile', [handle, from, to], () => {
      const preview = decodePreview(fixtures.previewBytes());
      const length = Math.hypot(to[0] - from[0], to[1] - from[1]);
      const distances = Array.from({ length: Math.floor(length) + 1 }, (_, i) => i);
      if (length > Math.floor(length)) distances.push(length);
      const samples = distances.flatMap((distance) => {
        const t = length > 0 ? distance / length : 0;
        const x = Math.floor(from[0] + (to[0] - from[0]) * t);
        const y = Math.floor(from[1] + (to[1] - from[1]) * t);
        if (x < 0 || y < 0 || x >= preview.width || y >= preview.height) return [];
        return [{ distance, x, y, values: [preview.pixels[(y * preview.width + x) * 4] ?? 0] }];
      });
      const angle = length > 0 ? (Math.atan2(-(to[1] - from[1]), to[0] - from[0]) * 180) / Math.PI : 0;
      return { from, to, length, angle, channels: ['I'], samples };
    });
  /** Pinned images, as the backend would keep them: new handles from 1000 on. */
  pins: PinnedImage[] = [];
  /** Images the fake knows by handle: the last run's and the pins. */
  #info(handle: number): ImageInfo {
    const info = (this.run && runImageInfo(this.run, handle)) ?? this.pins.find((pin) => pin.info.handle === handle)?.info;
    if (!info) throw { kind: 'stale_image', message: `image handle ${handle} is stale or unknown`, diagnostics: [] };
    return info;
  }
  /** A small mirror of `ov_session::relate` (the backend's is tested in `linked_views.rs`). */
  relateImages = (a: number, b: number, through?: PlacementRef | null) =>
    this.#answer('relateImages', through ? [a, b, through] : [a, b], (): ImageRelation => {
      if (through) return this.placedRelation ?? { kind: 'unrelated', a_to_b: null, view: null, problem: { code: 'unknown-placement', message: 'no such pose' } };
      if (this.defaultRelation) return this.defaultRelation;
      const ia = this.#info(a);
      const ib = this.#info(b);
      const unrelated = (code: string, message: string): ImageRelation => ({ kind: 'unrelated', a_to_b: null, view: null, problem: { code, message } });
      let m: Affine2 | null = null;
      let kind: ImageRelation['kind'] = 'unrelated';
      if (ia.source === ib.source) {
        const back = inverse(ib.to_source);
        if (back) [m, kind] = [compose(ia.to_source, back), 'same_acquisition'];
      } else if (ia.frame === ib.frame && ia.frame !== 'image') {
        const back = inverse(ib.to_frame);
        if (back) [m, kind] = [compose(ia.to_frame, back), 'shared_frame'];
      } else if (ia.frame === ib.frame) {
        return unrelated('images-not-registered', 'the images come from different acquisitions');
      } else {
        return unrelated('no-frame-relationship', 'different acquisitions in different frames');
      }
      if (!m) return unrelated('invalid-pixel-mapping', 'not invertible');
      const rotation = (-Math.atan2(m.c, m.a) * 180) / Math.PI;
      const turned = Math.abs(rotation) > 1e-6;
      const similar = Math.abs(m.a - m.d) < 1e-9 && Math.abs(m.b + m.c) < 1e-9;
      const exact = !turned && similar;
      return {
        kind,
        a_to_b: m,
        view: { scale: meanScale(m), rotation_degrees: turned ? rotation : 0, exact, approximation: exact ? null : 'centre and scale follow' },
        problem: null,
      };
    });
  /** Values as set by a test (`fakeValues`), else 0 inside the image. */
  fakeMappings: CalibrationQuery['mappings'] = [];
  fakeValues = new Map<string, number[]>();
  sampleValues = (handle: number, x: number, y: number) =>
    this.#answer('sampleValues', [handle, x, y], (): number[] | null => {
      const info = this.#info(handle);
      if (x < 0 || y < 0 || x >= info.width || y >= info.height) return null;
      return this.fakeValues.get(`${handle}:${x}:${y}`) ?? [0];
    });
  imageCalibration = (handle: number) =>
    this.#answer('imageCalibration', [handle], (): CalibrationQuery => {
      const info = this.#info(handle);
      const calibrated = info.calibration !== null;
      return {
        status: calibrated ? 'calibrated' : 'uncalibrated',
        frame: info.frame,
        calibration: info.calibration,
        problem: calibrated ? null : { code: 'uncalibrated', message: `frame ${info.frame} has no calibration: measurements are in pixels` },
        mapping: 'translation',
        physical: { distance: calibrated, angle: calibrated, circle: calibrated, rectangle: calibrated, area: calibrated, perimeter: calibrated },
        units: [
          { id: 'mm', symbol: 'mm', metres: 1e-3 },
          { id: 'um', symbol: 'µm', metres: 1e-6 },
        ],
        mappings: this.fakeMappings,
      };
    });
  /** What `shapeValues` answers: a rectangle is one, nothing else is anything. */
  shapeValues = (handle: number, shape: MeasureShape) =>
    this.#answer('shapeValues', [handle, shape], (): ShapeValue[] =>
      shape.shape === 'rectangle'
        ? [{ type: 'std.rectangle', value: { center: { x: shape.x + shape.width / 2, y: shape.y + shape.height / 2, frame: this.#info(handle).frame }, width: shape.width, height: shape.height } }]
        : [],
    );
  /** What `placeShape` answers instead of taking it as it is. */
  placedShape: ((shape: ShapeValue, assume: Assumption | null) => Carry) | null = null;
  placeShape = (subgraph: string | null, node: string, port: string, shape: ShapeValue, from: PictureSpace, assume: Assumption | null) =>
    this.#answer('placeShape', [subgraph, node, port, shape, from, assume], (): Carry => this.placedShape?.(shape, assume) ?? { relation: 'same_acquisition', assumed: null, shape, moved: false, pixels: null, problem: null, choices: [] });
  /** Pixel values like the backend; physical ones for a translation mapping only (the fake's images). */
  measureImage = (handle: number, shape: MeasureShape, unit: string | null, through: OutputRef | null = null) =>
    this.#answer('measureImage', through ? [handle, shape, unit, through] : [handle, shape, unit], (): Measurement => {
      const info = this.#info(handle);
      const cal = info.calibration;
      const chosen = unit ?? cal?.unit ?? 'mm';
      const unitMetres = chosen === 'um' ? 1e-6 : 1e-3;
      const symbol = chosen === 'um' ? 'µm' : 'mm';
      const k = cal ? cal.metres_per_unit / unitMetres : null;
      const v = (name: string, pixels: number, power = 1) => ({
        name,
        pixels,
        physical: k === null ? null : pixels * k ** power,
        unit: k === null ? null : power === 2 ? `${symbol}²` : symbol,
      });
      const values = (() => {
        switch (shape.shape) {
          case 'segment': {
            const [dx, dy] = [shape.to[0] - shape.from[0], shape.to[1] - shape.from[1]];
            const angle = (Math.atan2(-dy, dx) * 180) / Math.PI;
            return [v('length', Math.hypot(dx, dy)), { name: 'angle', pixels: angle, physical: k === null ? null : angle, unit: k === null ? null : '°' }];
          }
          case 'circle':
            return [v('radius', shape.radius), v('diameter', 2 * shape.radius), v('circumference', 2 * Math.PI * shape.radius), v('area', Math.PI * shape.radius ** 2, 2)];
          case 'rectangle':
            return [v('width', shape.width), v('height', shape.height), v('area', shape.width * shape.height, 2)];
          case 'polyline':
            return [v('length', shape.points.slice(1).reduce((sum, p, i) => sum + Math.hypot(p[0] - shape.points[i]![0], p[1] - shape.points[i]![1]), 0))];
          case 'angle':
            return [{ name: 'angle', pixels: 0, physical: null, unit: null }];
          case 'polygon': {
            const n = shape.points.length;
            let twice = 0;
            let perimeter = 0;
            for (let i = 0; i < n; i++) {
              const [a, b] = [shape.points[i]!, shape.points[(i + 1) % n]!];
              twice += a[0] * b[1] - b[0] * a[1];
              perimeter += Math.hypot(b[0] - a[0], b[1] - a[1]);
            }
            return [v('area', Math.abs(twice) / 2, 2), v('perimeter', perimeter)];
          }
        }
      })();
      return {
        values,
        limitation: cal ? null : `frame ${info.frame} has no calibration: measurements are in pixels`,
        calibration: cal ? `${cal.id}@${cal.version}` : null,
      };
    });
  pinImage = (handle: number, label: string) =>
    this.#answer('pinImage', [handle, label], () => {
      const info = this.run && runImageInfo(this.run, handle);
      if (!info) throw { kind: 'stale_image', message: `image handle ${handle} is stale or unknown`, diagnostics: [] };
      const pin: PinnedImage = { info: { ...info, handle: 1000 + this.pins.length }, label, pinned_from: handle };
      this.pins = [...this.pins, pin];
      return pin;
    });
  unpinImage = (handle: number) =>
    this.#answer('unpinImage', [handle], () => {
      this.pins = this.pins.filter((pin) => pin.info.handle !== handle);
    });
  pinnedImages = () => this.#answer('pinnedImages', [], () => this.pins);
  /** What `copyNodes` answers: the copied ids with no positions. Tests may replace it. */
  copyNodes = (subgraph: string | null, nodes: string[]) =>
    this.#answer('copyNodes', [subgraph, nodes], (): Fragment => ({ nodes: Object.fromEntries(nodes.map((id) => [id, this.copied(id)])), positions: {} }));
  /** The instance `copyNodes` puts in a fragment for a node id. */
  copied = (_id: string): NodeInstance => ({ type: 'std.threshold', version: 1, bindings: {} }) as unknown as NodeInstance;
  /** What `pasteCommands` answers: one `insert_node` per copied node, named `<id>_2`. Tests may replace it. */
  pasteCommands = (subgraph: string | null, fragment: Fragment, offset: Position) =>
    this.#answer('pasteCommands', [subgraph, fragment, offset], (): EditCommand[] =>
      Object.entries(fragment.nodes).map(([id, node]) => ({ op: 'insert_node', id: `${id}_2`, node, position: null }) as unknown as EditCommand),
    );
  /** The open dataset (`null`: none). Edits change it as the backend would. */
  dataset: DatasetView | null = null;
  datasetPath: string | null = 'parts.ovdata.json';
  folderPath: string | null = '/images';
  /** The files `import_folder` finds, by folder. */
  folders: Record<string, string[]> = { '/images': ['nominal.pgm', 'debris.pgm', 'missing.pgm'] };
  /** The outcome `runBatch` gives a sample, by name (default `accepted`). */
  batchOutcomes: Record<string, Outcome> = {};
  /** The outcome id a batch classifying by outcome gives a sample, by name (default `good`). */
  batchClassifications: Record<string, string> = {};
  /** When set, `runBatch` waits for it before answering (to test progress and cancel). */
  batchGate: Promise<void> | null = null;
  batchCancelled = false;
  /** What `batchProgress` answers. */
  batchProgressView: BatchProgress | null = null;

  newDataset = (path: string, name: string) =>
    this.#answer('newDataset', [path, name], () => {
      this.dataset = { path, dataset: { name, samples: [], next_id: 1 }, files: {}, check: { missing: [], changed: [] } };
      return structuredClone(this.dataset);
    });
  openDataset = (path: string) =>
    this.#answer('openDataset', [path], () => {
      if (!this.dataset) throw { kind: 'dataset', message: `cannot read ${path}`, diagnostics: [] };
      return structuredClone(this.dataset);
    });
  closeDataset = () => this.#answer('closeDataset', [], () => void (this.dataset = null));
  getDataset = () => this.#answer('getDataset', [], () => (this.dataset ? structuredClone(this.dataset) : null));
  editDataset = (edit: DatasetEdit) =>
    this.#answer('editDataset', [edit], () => {
      const view = this.dataset;
      if (!view) throw { kind: 'batch', message: 'no dataset is open', diagnostics: [] };
      const d = view.dataset;
      const find = (id: string) => {
        const sample = d.samples.find((s) => s.id === id);
        if (!sample) throw { kind: 'dataset', message: `there is no sample \`${id}\``, diagnostics: [] };
        return sample;
      };
      switch (edit.op) {
        case 'import_folder':
        case 'import_files': {
          const files = edit.op === 'import_folder' ? (this.folders[edit.folder] ?? []).map((f) => `${edit.folder}/${f}`) : edit.files;
          for (const file of [...files].sort()) {
            const path = file.split('/').pop() ?? file;
            if (d.samples.some((s) => s.path === path)) continue;
            const id = `s${String(d.next_id++).padStart(6, '0')}`;
            d.samples.push({ id, path, name: path.replace(/\.[^.]*$/, '') });
            view.files[id] = `/data/${path}`;
          }
          break;
        }
        case 'remove':
          edit.samples.forEach(find);
          d.samples = d.samples.filter((s) => !edit.samples.includes(s.id));
          break;
        case 'set_expected':
          find(edit.sample).expected = edit.expected;
          break;
        case 'set_tag': {
          const sample = find(edit.sample);
          const tags = new Set(sample.tags ?? []);
          if (edit.present) tags.add(edit.tag);
          else tags.delete(edit.tag);
          sample.tags = [...tags].sort();
          break;
        }
        case 'rename':
          find(edit.sample).name = edit.name;
          break;
        case 'describe':
          d.name = edit.name;
          d.description = edit.description;
          break;
      }
      return structuredClone(view);
    });
  runBatch = (request: BatchRequest) =>
    this.#answer('runBatch', [request], () => this.#batch(request)).then((report) => report);
  async #batch(request: BatchRequest): Promise<BatchReport> {
    if (this.batchGate) await this.batchGate;
    const samples = (this.dataset?.dataset.samples ?? []).filter((s) => request.samples.length === 0 || request.samples.includes(s.id));
    const results: SampleResult[] = samples.map((s) => {
      const classifying = request.outcome !== undefined && request.outcome !== null;
      const outcome: Outcome = this.batchCancelled ? 'cancelled' : (this.batchOutcomes[s.name] ?? (classifying ? 'classified' : 'accepted'));
      const classification = outcome === 'classified' ? (this.batchClassifications[s.name] ?? 'good') : undefined;
      const expected = s.expected ?? 'unknown';
      const agrees =
        expected === 'unknown' || outcome === 'invalid' || outcome === 'cancelled'
          ? undefined
          : (expected === 'good') === (outcome === 'accepted');
      return {
        sample: s.id,
        name: s.name,
        outcome,
        duration_ms: 1,
        ...(classification === undefined ? {} : { classification }),
        expected,
        ...(agrees === undefined ? {} : { agrees }),
        ...(outcome === 'invalid' ? { reason: 'locate (localization-failed): no part found' } : {}),
      };
    });
    const count = (o: Outcome) => results.filter((r) => r.outcome === o).length;
    const pair = (e: string, o: Outcome) => results.filter((r) => r.expected === e && r.outcome === o).length;
    // As the backend: expected class, then what was found, invalid apart.
    const byExpected: Record<string, Record<string, number>> = {};
    for (const r of results) {
      if (r.expected === 'unknown' || r.outcome === 'cancelled') continue;
      const found = r.outcome === 'classified' ? (r.classification ?? 'classified') : r.outcome;
      const row = (byExpected[r.expected] ??= {});
      row[found] = (row[found] ?? 0) + 1;
    }
    return {
      schema: 'openvision.batch',
      schema_version: 3,
      dataset: this.dataset?.dataset.name ?? '',
      workflow: 'w',
      input: request.input,
      verdict: request.verdict ?? 'pass',
      outcomes: [],
      results,
      counts: {
        accepted: count('accepted'),
        rejected: count('rejected'),
        classified: 0,
        invalid: count('invalid'),
        cancelled: count('cancelled'),
        by_outcome: {},
      },
      confusion: {},
      by_expected: byExpected,
      agreement: {
        good_accepted: pair('good', 'accepted'),
        good_rejected: pair('good', 'rejected'),
        defective_accepted: pair('defective', 'accepted'),
        defective_rejected: pair('defective', 'rejected'),
      },
      duration_ms: results.length,
    };
  }
  batchProgress = () => Promise.resolve(this.batchProgressView);
  cancelBatch = () => this.#answer('cancelBatch', [], () => void (this.batchCancelled = true));
  pickDatasetPath = (create: boolean) => this.#answer('pickDatasetPath', [create], () => this.datasetPath);
  pickFolder = () => this.#answer('pickFolder', [], () => this.folderPath);
  /** What the image file dialog answers. */
  imageFiles: string[] | null = ['/more/extra.png'];
  pickImageFiles = () => this.#answer('pickImageFiles', [], () => this.imageFiles);
  fetchThumbnail = (sample: string, maxDimension: number): Promise<Preview> =>
    this.#answer('fetchThumbnail', [sample, maxDimension], () => decodePreview(fixtures.previewBytes()));
  pickOpenPath = () => this.#answer('pickOpenPath', [], () => this.openPath);
  pickSavePath = (suggested: string | null) => this.#answer('pickSavePath', [suggested], () => this.savePath);
  confirm = (message: string) => this.#answer('confirm', [message], () => this.confirmAnswer);
  /** Asks as closing the window does. */
  leave: ((about: Leaving) => Promise<boolean>) | null = null;
  onLeaving = (ask: (about: Leaving) => Promise<boolean>): void => void (this.leave = ask);
  /** What the resource dialogs answer. */
  /** What `relateImages` answers when a pose is chosen (`through`). */
  placedRelation: ImageRelation | null = null;
  /** What `relateImages` answers without a chosen pose, instead of the mirror of the backend. */
  defaultRelation: ImageRelation | null = null;
  resourceSavePath: string | null = 'C:/work/bracket.ovpattern.json';
  resourcePath: string | null = 'C:/work/bracket.ovpattern.json';
  /** Files that exist: exporting over one is refused unless `overwrite`. */
  existingFiles = new Set<string>();
  resourceInfo = (path: string): ResourceInfo => ({
    ty: 'std.pattern_model',
    format: {
      format: 'openvision.pattern',
      version: 1,
      suffix: '.ovpattern.json',
      description: 'A pattern model.',
      max_bytes: 67108864,
      loader: { node: 'std.pattern.load', path: 'path' },
    },
    version: 1,
    files: [path, path.replace('.ovpattern.json', '.template.png')],
    bytes: 1234,
    summary: { name: 'bracket', checksum: '925fccbb83c882f6', details: { template: '76×76 gray8' } },
  });
  exportOutput = (node: NodeId, port: PortId, path: string, overwrite: boolean) =>
    this.#answer('exportOutput', [node, port, path, overwrite], () => {
      if (this.existingFiles.has(path) && !overwrite) {
        throw new BackendError({
          kind: 'resource',
          message: `${path} exists already`,
          diagnostics: [{ severity: 'error', code: 'resource-exists', message: 'exists', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      this.existingFiles.add(path);
      return this.resourceInfo(path);
    });
  /** The plots `outputPlot` answers, by `node:port:index`. */
  plots = new Map<string, Plot>();
  outputPlot = (node: NodeId, port: PortId, index: number) =>
    this.#answer('outputPlot', [node, port, index], () => {
      const plot = this.plots.get(`${node}:${port}:${index}`);
      if (!plot) {
        throw new BackendError({
          kind: 'plot',
          message: `output ${port} of ${node} has no plot ${index}`,
          diagnostics: [{ severity: 'error', code: 'plot-unavailable', message: 'no plot', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      return plot;
    });
  /** The windows `tensorWindow` answers, by `node:port:index` (index comma-separated). */
  tensorWindows = new Map<string, TensorWindow>();
  tensorWindow = (node: NodeId, port: PortId, index: number[], offset: number, limit: number) =>
    this.#answer('tensorWindow', [node, port, index, offset, limit], () => {
      const window = this.tensorWindows.get(`${node}:${port}:${index.join(',')}`);
      if (!window) {
        throw new BackendError({
          kind: 'tensor',
          message: `output ${port} of ${node} is not a tensor of the last run`,
          diagnostics: [{ severity: 'error', code: 'tensor-unavailable', message: 'no tensor', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      return window;
    });
  /** The maps `tensorFeatureMap` answers, by `node:port:index`. */
  featureMaps = new Map<string, FeatureMap>();
  tensorFeatureMap = (node: NodeId, port: PortId, index: number[], maxSide: number) =>
    this.#answer('tensorFeatureMap', [node, port, index, maxSide], () => {
      const map = this.featureMaps.get(`${node}:${port}:${index.join(',')}`);
      if (!map) {
        throw new BackendError({
          kind: 'tensor',
          message: `output ${port} of ${node} has no map at ${index.join(',')}`,
          diagnostics: [{ severity: 'error', code: 'invalid-index', message: 'no map', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      return map;
    });
  inspectResource = (path: string) => this.#answer('inspectResource', [path], () => this.resourceInfo(path));
  referenceResource = (path: string) =>
    this.#answer('referenceResource', [path], (): ResourceReference => ({
      info: this.resourceInfo(path),
      node: 'bracket_model',
      path: 'bracket.ovpattern.json',
      commands: [
        { op: 'add_node', node_type: 'std.pattern.load', id: 'bracket_model', position: null },
        { op: 'set_binding', node: 'bracket_model', port: 'path', binding: { const: 'bracket.ovpattern.json' } },
      ] as unknown as EditCommand[],
    }));
  /** What `previewResource` answers: a summary built from the options. */
  previewSummary = (options: Record<string, unknown>): ResourceSummary => ({
    name: String(options.name ?? options.id ?? 'model'),
    checksum: 'sha256:00ff',
    details: { id: String(options.id ?? ''), version: String(options.version ?? ''), task: String(options.task ?? 'custom') },
    tables: [{ title: 'Inputs', columns: ['name', 'element', 'shape'], rows: [['x', 'f32', '[batch × 3]']], total_rows: 1 }],
  });
  previewResource = (format: string, source: string, options: Record<string, unknown>) =>
    this.#answer('previewResource', [format, source, options], () => {
      if (typeof options.id === 'string' && !/^[a-z0-9_]+(\.[a-z0-9_]+)*$/.test(options.id)) {
        throw new BackendError({
          kind: 'resource',
          message: `\`${options.id}\` is not a model id`,
          diagnostics: [{ severity: 'error', code: 'invalid-model-id', message: 'not a model id', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      return this.previewSummary(options);
    });
  createResource = (source: string, options: Record<string, unknown>, path: string, overwrite: boolean) =>
    this.#answer('createResource', [source, options, path, overwrite], () => {
      if (this.existingFiles.has(path) && !overwrite) {
        throw new BackendError({
          kind: 'resource',
          message: `${path} exists already`,
          diagnostics: [{ severity: 'error', code: 'resource-exists', message: 'exists', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      this.existingFiles.add(path);
      return { ...this.resourceInfo(path), summary: this.previewSummary(options) };
    });
  createStarter = (resource: string, to: string, overwrite: boolean) =>
    this.#answer('createStarter', [resource, to, overwrite], () => {
      if (this.existingFiles.has(to) && !overwrite) {
        throw new BackendError({
          kind: 'resource',
          message: `${to} exists already`,
          diagnostics: [{ severity: 'error', code: 'workflow-exists', message: 'exists', location: { kind: 'workflow' } } as unknown as Diagnostic],
        });
      }
      this.existingFiles.add(to);
      return to;
    });
  /** What `resourceUses` answers. */
  uses: ResourceUse[] = [];
  resourceUses = () => this.#answer('resourceUses', [], () => this.uses);
  replaceResource = (subgraph: SubgraphId | null, node: NodeId, path: string) =>
    this.#answer('replaceResource', [subgraph, node, path], (): ResourceReference => ({
      info: this.resourceInfo(path),
      node,
      path,
      commands: [{ op: 'set_binding', node, port: 'path', binding: { const: path } }] as unknown as EditCommand[],
    }));
  sourcePath: string | null = 'C:/work/part.onnx';
  pickSourcePath = (suffixes: string[]) => this.#answer('pickSourcePath', [suffixes], () => this.sourcePath);
  pickResourceSavePath = (suggested: string, suffix: string) =>
    this.#answer('pickResourceSavePath', [suggested, suffix], () => this.resourceSavePath);
  pickResourcePath = (suffixes: string[]) => this.#answer('pickResourcePath', [suffixes], () => this.resourcePath);
  /** What `testInterface` answers. */
  testInterfaceEnabled = false;
  testInterface = () => Promise.resolve(this.testInterfaceEnabled);
}

/** The metadata of image `handle` among the outputs of a run, nested runs included. */
function runImageInfo(run: RunView, handle: number): ImageInfo | null {
  return runImages(run).find((value) => value.info.handle === handle)?.info ?? null;
}
