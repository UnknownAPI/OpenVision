// Application state. A thin, reactive projection of what the backend
// reports: the catalog, the current document snapshot and the last run.
// Nothing here computes workflow semantics.

import { untrack } from 'svelte';
import type { CanvasComment } from '$lib/bindings/CanvasComment';
import type { Breakpoint } from '$lib/bindings/Breakpoint';
import type { Patch } from '$lib/bindings/data/Patch';
import type { PlacementRef } from '$lib/bindings/PlacementRef';
import { DatasetModel } from './datasets.svelte';
import { filePorts, type FilePort } from '$lib/properties/files';
import { insideOf } from '$lib/shell/project.svelte';
import { ResourceModel } from './resource-manager.svelte';
import type { DataModel } from './data.svelte';
import type { StudioModel } from './studio.svelte';
import { DebugModel } from './debug.svelte';
import type { TasksModel } from './tasks.svelte';
import type { ShellModel, Theme } from '$lib/shell/shell.svelte';
import { between, flag, list, Memory, orNull, shape, Shelf, small, soon, text, type Check, type Small } from '$lib/shell/kept';
import { Workbench } from '$lib/shell/workbench.svelte';
import { ChangeModel } from './change.svelte';
import { ExperimentModel } from './experiment.svelte';
import { TryModel } from './trying.svelte';
import { installTestInterface } from '$lib/viewer/probe';
import type { Catalog } from '$lib/bindings/Catalog';
import type { CatalogNode } from '$lib/bindings/CatalogNode';
import type { Diagnostic } from '$lib/bindings/Diagnostic';
import type { DiskStatus } from '$lib/bindings/DiskStatus';
import type { DocumentChanges } from '$lib/bindings/DocumentChanges';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Fragment } from '$lib/bindings/Fragment';
import type { FunctionUse } from '$lib/bindings/FunctionUse';
import type { LayoutUpdate } from '$lib/bindings/LayoutUpdate';
import type { Literal } from '$lib/bindings/Literal';
import type { NodeId } from '$lib/bindings/NodeId';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { OutputView } from '$lib/bindings/OutputView';
import type { PinnedImage } from '$lib/bindings/PinnedImage';
import type { PortId } from '$lib/bindings/PortId';
import type { RunView } from '$lib/bindings/RunView';
import { MeasureTool } from '$lib/viewer/measure-tool.svelte';
import { clearEmphasis } from './emphasis.svelte';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { VariableId } from '$lib/bindings/VariableId';
import { toBackendError, type Backend, type BackendError } from '$lib/backend/api';
import type { ResourceInfo } from '$lib/bindings/ResourceInfo';
import { beginConnection, endConnection, setCandidates } from '$lib/graph/connection.svelte';
import { differing } from '$lib/changes';
import { WAITING } from '$lib/graph/marks';
import { graphOf, hadBefore, outOfDate, projectGraph, soFar, type Graph, type GraphContent } from '$lib/graph/projection';
import { runAt, subgraphsAlong, type RunStep } from '$lib/graph/trace';
import type { NestedRun } from '$lib/bindings/NestedRun';
import type { RunProgressView } from '$lib/bindings/RunProgressView';
import type { Position } from '$lib/bindings/Position';
import type { PortDirection } from '$lib/bindings/PortDirection';
import type { TypeDefinition } from '$lib/bindings/TypeDefinition';
import type { Type } from '$lib/bindings/Type';
import type { TypeId } from '$lib/bindings/TypeId';
import type { ExpressionCheck } from '$lib/bindings/ExpressionCheck';
import type { ExpressionTarget } from '$lib/bindings/ExpressionTarget';
import type { TypeMap } from '$lib/types';
import { outputPath, outputsAt, valueKey } from '$lib/viewer/overlays';
import type { Overlay } from '$lib/bindings/Overlay';
import { freshGroupId } from '$lib/graph/groups';
import { share } from '$lib/share';
import { builtInLook, BUILT_IN_PRESETS, matchingPreset, moveLayer, newLayer, presetOf, savePreset, type BuiltInPreset, type Layer, type LayerLook, type LayerPreset, type LayerStyle } from '$lib/viewer/layers';

/** How often a run in progress is asked for its progress (and a debug run where it waits). */
export const RUN_POLL_MS = 150;

export const AUTO_RUN_DELAY_MS = 300;

export type BottomTab = string;

export interface ImageSelection {
  /** The node, or its path inside subgraph runs (`call/0/load`). */
  node: string;
  /** The port, followed for an image inside a value by its path (`difference?`). */
  port: PortId;
}

/**
 * A value whose handles the image viewer shows for dragging: the constant of
 * a node input, or the stored value of a variable (a constant's value, the
 * default of a configuration variable).
 */
export type EditTarget =
  | {
      kind: 'input';
      /** The graph the node is in; `null` for the workflow's own. */
      scope: SubgraphId | null;
      node: NodeId;
      port: PortId;
      type: Type;
    }
  | {
      kind: 'variable';
      /** The graph the variable is declared in; `null` for the workflow's own. */
      scope: SubgraphId | null;
      id: VariableId;
      type: Type;
    };

/** How the status line names an edit target. */
/** The node a paste command inserts, looking through `within`. */
function insertedNode(command: EditCommand): NodeId[] {
  if (command.op === 'within') return insertedNode(command.command);
  return command.op === 'insert_node' && command.id !== null ? [command.id] : [];
}

export function editLabel(target: EditTarget): string {
  return target.kind === 'input' ? `${target.node}.${target.port}` : `variable ${target.id}`;
}

export interface ImageView {
  width: number;
  height: number;
  cx: number;
  cy: number;
  scale: number;
}

/** Where one was in a document. */
interface Place {
  scopePath: SubgraphId[];
  selection: NodeId[];
  bottomTab: BottomTab;
  imageSelection: ImageSelection | null;
  imageView: ImageView | null;
  /** Of the graph, from the corner of the window: the panels around it may have other widths. */
  viewport: { x: number; y: number; zoom: number } | null;
  memory: Record<string, Small>;
  /** Overlay presets saved for this workflow (`viewer/layers.ts`). */
  overlayPresets: LayerPreset[];
}
const optional =
  <T>(is: Check<T>): Check<T | undefined> =>
  (v): v is T | undefined =>
    v === undefined || is(v);
const layerStyle = shape<LayerStyle>({
  color: text(40),
  width: between(0, 100),
  opacity: between(0, 1),
  line: optional((v): v is NonNullable<LayerStyle['line']> => v === 'solid' || v === 'dashed' || v === 'dotted'),
  fill: optional(flag),
  labels: optional(flag),
});
const layerPreset = shape<LayerPreset>({
  name: text(80),
  layers: list(shape<Layer>({ key: text(400), visible: flag, style: layerStyle, group: text(80), locked: flag }), 200),
  hiddenGroups: list(text(80), 100),
  labelsHidden: flag,
  opacity: between(0, 1),
});
const anywhere = between(-1e9, 1e9);
const PLACES = new Shelf<Place>(
  'openvision.places',
  2,
  {
    scopePath: list(text(200), 50),
    selection: list(text(200), 500),
    bottomTab: text(80),
    imageSelection: orNull(shape<ImageSelection>({ node: text(), port: text() })),
    imageView: orNull(shape<ImageView>({ width: between(1, 1e6), height: between(1, 1e6), cx: anywhere, cy: anywhere, scale: between(1e-4, 1e4) })),
    viewport: orNull(shape({ x: anywhere, y: anywhere, zoom: between(0.05, 10) })),
    memory: small,
    overlayPresets: list(layerPreset, 40),
  },
  { scopePath: [], selection: [], bottomTab: 'problems', imageSelection: null, imageView: null, viewport: null, memory: {}, overlayPresets: [] },
);

export class AppModel {
  /** The window this document is open in, with what belongs to no document. */
  readonly bench: Workbench;
  /** The number the backend knows it by. */
  id: number | null = null;
  get catalog(): Catalog | null {
    return this.bench.catalog;
  }
  set catalog(catalog: Catalog | null) {
    this.bench.catalog = catalog;
  }
  #doc = $state.raw<DocumentState | null>(null);
  /**
   * The document as the backend last answered. Parts of it that are what
   * they were are the same objects as before (`$lib/share`), so that a change
   * of one node draws one node.
   */
  get doc(): DocumentState | null {
    return this.#doc;
  }
  set doc(next: DocumentState | null) {
    this.#doc = share(this.#doc, next);
  }
  run = $state.raw<RunView | null>(null);
  /** How many runs have ended in this window: two runs may look the same. */
  runsEnded = $state(0);
  running = $state(false);
  /** The most recent failed operation, shown until dismissed or superseded. */
  error = $state.raw<BackendError | null>(null);
  selection = $state.raw<NodeId[]>([]);
  imageSelection = $state.raw<ImageSelection | null>(null);
  /** Images kept across runs (`pinImage`); released with the document. */
  pins = $state.raw<PinnedImage[]>([]);
  /**
   * Nodes copied with `copySelection`. Kept by this window, not the system
   * clipboard, and across documents: a fragment pastes into any graph.
   */
  get clipboard(): Fragment | null {
    return this.bench.clipboard;
  }
  set clipboard(fragment: Fragment | null) {
    this.bench.clipboard = fragment;
  }
  /** How often the clipboard was pasted: each paste lands further away. */
  #pastes = 0;
  /** A pinned image shown instead of a run image, by its handle. */
  pinSelection = $state<number | null>(null);
  /** Whether the image viewer shows a second pane for comparison. */
  comparing = $state(false);
  /** The viewer covers the window. Presentation only, never in the layout. */
  viewerMaximised = $state(false);
  /** What the comparison pane shows: a run image key (`valueKey`) or `pin:<handle>`. */
  compareKey = $state<string | null>(null);
  /** Whether the panes follow each other where their images are spatially related (ADR 0032). */
  syncViews = $state(true);
  /**
   * Unrelated images (no known spatial relation) are compared side by side
   * unlinked; with this, by pixel position instead (explicitly not
   * registered).
   */
  alignPixels = $state(false);
  /**
   * The pose of the last run the panes are related through, chosen by the
   * person when several relate them differently (`ambiguous-placement`).
   */
  linkThrough = $state.raw<PlacementRef | null>(null);
  /** The image handle each pane shows. */
  paneHandles = $state.raw<{ primary: number | null; compare: number | null }>({ primary: null, compare: null });
  /**
   * The last view a pane moved to: the point of its image (pixel
   * coordinates) at the centre of the view, and its zoom; `from` names the
   * pane. The other pane maps it through the images' relation.
   */
  sharedView = $state.raw<{ handle: number; cx: number; cy: number; scale: number; from: string } | null>(null);
  /** The pointer of a pane over its image (pixel coordinates), for the other pane's crosshair. */
  linkedCursor = $state.raw<{ handle: number; x: number; y: number; from: string } | null>(null);
  /**
   * Overlay layers: run values (`valueKey`) whose overlays the viewer draws
   * besides the selected node's, bottom first, each with its visibility
   * and style. Presentation of this window only: never saved, never part
   * of the workflow.
   */
  layers = $state.raw<Layer[]>([]);
  /**
   * What a diagnostic plot points at in the image (ADR 0043): the position
   * under its cursor or its selected marker, drawn highlighted by the viewer
   * over an image of its frame; `null` when no plot points anywhere.
   */
  plotFocus = $state.raw<Overlay | null>(null);
  /** The run values that have a layer. */
  shownOverlays = $derived(this.layers.map((layer) => layer.key));
  /** Hides every overlay at once; the layers keep their own visibility. */
  overlaysHidden = $state(false);
  /** The layer that is looked at alone for a moment; each keeps its own visibility. */
  overlayAlone = $state<string | null>(null);
  /** Overlay text (labels) is not drawn on any layer (showcase: labels repeated on every item cover the image). */
  overlayLabelsHidden = $state(false);
  /** Layer groups that are not drawn (`Layer.group`). */
  hiddenGroups = $state.raw<string[]>([]);
  /** Multiplies the opacity of every layer. */
  overlayOpacity = $state(1);
  /** Overlay presets saved for this workflow, kept with its place in this window, never in the file. */
  overlayPresets = $state.raw<LayerPreset[]>([]);
  /** How the overlays look now. */
  get overlayLook(): LayerLook {
    return { layers: this.layers, hiddenGroups: this.hiddenGroups, labelsHidden: this.overlayLabelsHidden, opacity: this.overlayOpacity };
  }
  /** The preset the overlays look like exactly now, or null. */
  readonly overlayPreset = $derived(matchingPreset(this.overlayLook, this.overlayPresets));
  /** The constant edited in the image viewer, if any. */
  editTarget = $state.raw<EditTarget | null>(null);
  #bottomTab = $state<BottomTab>('problems');
  /** What the panel below the graph shows. */
  get bottomTab(): BottomTab {
    return this.#bottomTab;
  }
  /** Led somewhere, the panel opens; the results of every run do not open it. */
  set bottomTab(tab: BottomTab) {
    this.#bottomTab = tab;
    if (tab !== 'results') this.shell.lower = true;
  }
  get theme(): Theme {
    return this.bench.theme;
  }
  /** Increases whenever a different document becomes current. */
  documentEpoch = $state(0);
  /** Increases when something outside the canvas changes the selection. */
  selectionEpoch = $state(0);
  /**
   * The subgraphs opened one inside the other, outermost first. Empty while
   * the canvas shows the workflow's own graph. This is where the user is
   * looking, not part of the document.
   */
  scopePath = $state.raw<SubgraphId[]>([]);

  #backend: Backend;
  /** What of the window is shown. */
  get shell(): ShellModel {
    return this.bench.shell;
  }
  /** What parts of the window remember for this document: searches, folds, how far a list was scrolled. */
  readonly memory = new Memory({}, () => this.#remember());
  /** Where the person looks in the picture, when it is not all of it: its size, the point in the middle, the zoom. */
  imageView = $state.raw<ImageView | null>(null);
  /** What the canvas shows, or showed when it went away, and where in the window. */
  seen: { epoch: number; scope: SubgraphId | null; pane: number | null; viewport: { x: number; y: number; zoom: number }; left: number; top: number } | null = null;
  readonly #end: () => void;
  /** The dataset open beside the document, and batches over it. */
  readonly datasets: DatasetModel = new DatasetModel(this);
  /** Resource files: created from source files, checked, referenced and replaced (ADR 0057). */
  readonly resources: ResourceModel = new ResourceModel(this);
  get studio(): StudioModel {
    return this.bench.studio;
  }
  /** The Dataset Studio: datasets, annotations and evaluation. */
  get data(): DataModel {
    return this.bench.data;
  }
  /** Breakpoints and the debug run in progress. */
  readonly debug: DebugModel = new DebugModel(this);
  /** Runs use what did not change since an earlier run again (docs/performance.md); automatic ones always do. */
  reuse = $state(false);
  /** Work in the background, of every program. */
  get tasks(): TasksModel {
    return this.bench.tasks;
  }
  /** Values tried without changing the workflow. */
  readonly trying: TryModel = new TryModel(this);
  /** What the last change, or the one in the hand, did to the results. */
  readonly change: ChangeModel = new ChangeModel(this);
  readonly experiment = new ExperimentModel(this);
  /**
   * The experiment file this document is the copy of (docs/experiments.md):
   * saving keeps it there, never in a workflow file.
   */
  experimentOf = $state<string | null>(null);
  /** What results are shown of: the last run, or it with a preview in it. */
  readonly shownResults = $derived<RunView | null>(this.change.runBefore ?? this.trying.over(this.run));

  constructor(backend: Backend, bench?: Workbench) {
    this.#backend = backend;
    this.bench = bench ?? new Workbench(backend, this);
    this.#end = $effect.root(() => {
      $effect(() => {
        void JSON.stringify(this.#standing());
        untrack(() => this.#remember());
      });
      $effect(() => {
        void this.doc?.revision;
        void this.scope;
        const node = this.following ? this.selectedNode : null;
        untrack(() => void this.#follow(node));
      });
      $effect(() => {
        const { run } = this;
        untrack(() => void this.change.follow(run));
      });
      $effect(() => {
        const doc = this.doc;
        // Read so that the effect follows both counters and the switch.
        const due = this.autoRun && doc !== null && doc.valid && doc.recompute.automatic && (this.run === null || this.runIsStale);
        void doc?.revision;
        void doc?.inputs_revision;
        if (due) untrack(() => this.#scheduleAutoRun());
      });
    });
  }

  /** Runs a little after the last of a burst of changes (dragging, typing). */
  #scheduleAutoRun(): void {
    if (this.#autoTimer !== null) clearTimeout(this.#autoTimer);
    this.autoPending = true;
    this.#autoTimer = setTimeout(() => {
      this.#autoTimer = null;
      this.autoPending = false;
      const doc = this.doc;
      if (!this.autoRun || !doc?.valid || !doc.recompute.automatic) return;
      // A new run would end the debug run the person is stepping through.
      if (this.debug.active) return;
      // Already run by hand meanwhile.
      if (this.run !== null && !this.runIsStale && !this.running) return;
      // A run of an earlier state is obsolete: a new run replaces it.
      void this.runWorkflow({ restart: true, automatic: true });
    }, AUTO_RUN_DELAY_MS);
  }

  get backend(): Backend {
    return this.#backend;
  }

  /** This is the document the backend knows by `id`. */
  attach(id: number): void {
    this.id = id;
    this.#backend = this.bench.backend.documents.at(id);
  }

  /** The document is closed: nothing follows it any more. */
  dispose(): void {
    this.#end();
    if (this.#autoTimer !== null) clearTimeout(this.#autoTimer);
    this.autoPending = false;
    this.autoRun = false;
  }

  /** Nothing was done here: opening a file may take its place. */
  get blank(): boolean {
    const { doc } = this;
    if (!doc || doc.path !== null || doc.dirty || doc.can_undo || doc.can_redo) return false;
    return Object.keys(doc.workflow.nodes).length === 0 && Object.keys(doc.workflow.subgraphs ?? {}).length === 0;
  }

  // Where one was, kept by the file of the document (`shell/kept.ts`).

  #standing(): Omit<Place, 'memory' | 'overlayPresets'> {
    const { scopePath, selection, bottomTab, imageSelection, imageView } = this;
    const { seen } = this;
    const here = seen !== null && seen.epoch === this.documentEpoch && seen.scope === this.scope;
    const viewport = here ? { x: seen.viewport.x + seen.left, y: seen.viewport.y + seen.top, zoom: seen.viewport.zoom } : null;
    return { scopePath, selection, bottomTab, imageSelection, imageView, viewport };
  }
  look(seen: NonNullable<AppModel['seen']>): void {
    this.seen = seen;
    this.#remember();
  }
  #remember(): void {
    const path = this.doc?.path ?? null;
    if (path !== null) soon(`place ${path}`, () => PLACES.put(path, { ...this.#standing(), memory: this.memory.all(), overlayPresets: this.overlayPresets }));
  }
  /** A recording somebody asked to see; the panel of recordings opens it. */
  recordingWanted = $state<string | null>(null);
  /** Goes back to where one was. What is no longer there is passed over. */
  #recall(): void {
    const doc = this.doc;
    const was = doc?.path ? PLACES.get(doc.path) : null;
    this.memory.replace(was?.memory ?? {});
    this.imageView = was?.imageView ?? null;
    this.overlayPresets = was?.overlayPresets ?? [];
    if (!doc || !was) return;
    const known = was.scopePath.findIndex((id) => doc.workflow.subgraphs?.[id] === undefined);
    this.scopePath = known < 0 ? was.scopePath : was.scopePath.slice(0, known);
    this.#bottomTab = was.bottomTab;
    this.imageSelection = was.imageSelection;
    this.selection = was.selection.filter((id) => this.current?.nodes[id] !== undefined);
    // For the epoch that begins with this document.
    if (was.viewport && known < 0) this.seen = { epoch: this.documentEpoch + 1, scope: this.scope, pane: null, viewport: was.viewport, left: 0, top: 0 };
  }

  /** Node definitions by type id, as registered in the backend. */
  definitions = $derived.by(() => {
    const map = new Map<NodeTypeId, CatalogNode>();
    for (const node of this.catalog?.nodes ?? []) map.set(node.definition.id, node);
    return map;
  });

  /** Type definitions by id, as registered in the backend. */
  types = $derived.by<TypeMap>(() => {
    const map = new Map<TypeId, TypeDefinition>();
    for (const type of this.catalog?.types ?? []) map.set(type.id, type);
    return map;
  });

  /** The subgraph whose graph is shown; `null` for the workflow's own. */
  scope = $derived<SubgraphId | null>(this.scopePath[this.scopePath.length - 1] ?? null);

  /**
   * Which run of the subgraph that is shown the canvas shows results of:
   * one step per open subgraph. Empty when none is chosen.
   */
  shownRun = $state.raw<RunStep[]>([]);
  /** That run, if the last run has it and it is a run of what is shown. */
  nestedRun = $derived.by<NestedRun | null>(() => {
    const report = (this.change.runBefore ?? this.run)?.report ?? null;
    const along = subgraphsAlong(report, this.shownRun);
    if (!along || along.length === 0 || along.length !== this.scopePath.length) return null;
    if (along.some((subgraph, depth) => subgraph !== this.scopePath[depth])) return null;
    return runAt(report, this.shownRun);
  });
  /** What the run in progress has done so far. */
  progress = $state.raw<RunProgressView | null>(null);
  /** Somebody asked the run to stop. Said at once: a step inside a library may have to end first. */
  stopping = $state(false);

  /** Inputs, outputs, variables and nodes of the graph that is shown. */
  current = $derived.by<GraphContent | null>(() => (this.doc ? graphOf(this.doc, this.scope) : null));

  #drawn: Graph = { nodes: [], edges: [] };
  /** What the canvas and the inspector draw, derived from backend state. */
  graph = $derived.by<Graph>(() => {
    if (!this.doc) return { nodes: [], edges: [] };
    const graph = projectGraph(this.doc, this.definitions, this.scope === null ? this.shownResults : (this.change.runBefore ?? this.run), this.types, this.scope, this.nestedRun);
    // Breakpoints and the paused node are the editor's, not the document's.
    const paused = this.debug.pausedHere ? this.debug.paused : null;
    const differs = differing(this.differences, this.scope);
    const { marks, before } = this.change;
    // What the changed inputs had, while that is looked at.
    if (before) hadBefore(graph, this.change.last?.changes ?? [], this.scope);
    for (const node of graph.nodes) {
      const mark = this.scope === null ? marks.get(node.id) : undefined;
      if (before || (mark && mark.how !== 'waiting')) node.data.stale = false;
      node.data.mark = mark ?? (node.data.stale ? WAITING : null);
      node.data.breakpoints = this.debug.at(node.id);
      node.data.differs = differs.get(node.id) ?? null;
      node.data.paused = paused?.node === node.id ? paused.when : null;
      if (paused) soFar(node.data, paused, this.types);
    }
    // A node that shows what it showed is the same object as before.
    this.#drawn = share(this.#drawn, graph);
    return this.#drawn;
  });

  diagnostics = $derived<Diagnostic[]>(this.doc?.diagnostics ?? []);
  /** The diagnostics of the graph that is shown. */
  scopeDiagnostics = $derived<Diagnostic[]>(
    this.diagnostics.filter((d) => (d.location.subgraph ?? null) === this.scope),
  );
  /** What is wrong at a node, of the workflow and of the last run: each node once, errors first. */
  problems = $derived.by<{ subgraph: SubgraphId | null; node: NodeId }[]>(() => {
    const found = new Map<string, { subgraph: SubgraphId | null; node: NodeId }>();
    const note = (subgraph: SubgraphId | null, node: NodeId | null | undefined) => node && found.set(`${subgraph ?? ''}/${node}`, { subgraph, node });
    for (const severity of ['error', 'warning']) for (const d of this.diagnostics) if (d.severity === severity) note(d.location.subgraph ?? null, d.location.node);
    for (const report of this.run?.report.nodes ?? []) if (report.error) note(null, report.node);
    return [...found.values()];
  });
  /** Goes to the problem after (or before) the one that is chosen. */
  nextProblem(by: 1 | -1): void {
    const all = this.problems;
    if (all.length === 0) return;
    const at = all.findIndex((p) => p.subgraph === this.scope && p.node === this.selectedNode);
    const next = all[at < 0 ? (by > 0 ? 0 : all.length - 1) : (at + by + all.length) % all.length]!;
    if (next.subgraph === this.scope) this.focusNode(next.node);
    else this.revealNode(next.subgraph, next.node);
  }
  errorCount = $derived(this.diagnostics.filter((d) => d.severity === 'error').length);
  warningCount = $derived(this.diagnostics.filter((d) => d.severity === 'warning').length);

  /** True when the workflow or the run inputs changed after the displayed run was computed. */
  runIsStale = $derived(this.run !== null && this.doc !== null && outOfDate(this.run, this.doc));

  /**
   * Run again by itself after an edit or a change of run inputs, where the
   * document's execution policy allows it (`doc.recompute`): never for a
   * workflow with state, effects or host resources.
   */
  autoRun = $state(false);
  /** A change is waiting for the run Live will start in a moment. */
  autoPending = $state(false);
  /** Why the document is not recomputed automatically; empty when it may be. */
  autoRunBlockers = $derived(this.doc?.recompute.blockers ?? []);
  #autoTimer: ReturnType<typeof setTimeout> | null = null;
  /** Which run is the latest; an older one's end does not touch the state. */
  #runTicket = 0;

  selectedNode = $derived(this.selection.length === 1 ? (this.selection[0] ?? null) : null);

  async init(): Promise<void> {
    await this.#guard(async () => {
      this.catalog ??= await this.#backend.getCatalog();
      this.doc = await this.#backend.getDocument();
      this.run = await this.#backend.getLastRun();
      this.experimentOf = await this.#backend.documentExperiment().catch(() => null);
      clearEmphasis();
      this.#recall();
      this.documentEpoch += 1;
    });
    await this.datasets.load().catch(() => undefined);
    // The read-only test interface, in debug builds started for the
    // end-to-end scenarios only.
    if (await this.#backend.testInterface().catch(() => false)) installTestInterface(window);
  }

  /** Runs an operation, recording a failure instead of throwing. */
  /** Runs an operation of another part of the model, showing its error as the model's. */
  attempt(operation: () => Promise<void>): Promise<boolean> {
    return this.#guard(operation);
  }

  /** The automatic work the error shown is of; null: something a person did. */
  #failed: string | null = null;

  /**
   * What fails is said until something a person does succeeds. `by` names work
   * that goes on by itself (the place of the graph, a run after an edit): its
   * success takes back only what it said itself.
   */
  async #guard(operation: () => Promise<void>, by: string | null = null): Promise<boolean> {
    try {
      await operation();
      if (by === null || this.#failed === by) this.error = null;
      return true;
    } catch (error) {
      this.error = toBackendError(error);
      this.#failed = by;
      return false;
    }
  }

  /** Shows the document the backend has under this number. */
  refresh(): Promise<boolean> {
    return this.#inOrder(() => this.#guard(async () => this.#replaceDocument(await this.#backend.getDocument())));
  }

  #measures: Partial<Record<'primary' | 'compare', MeasureTool>> = {};
  /** What was measured in a viewer; it is there again when the viewer is. */
  measuresOf(pane: 'primary' | 'compare'): MeasureTool {
    return (this.#measures[pane] ??= new MeasureTool(() => this.#backend));
  }

  async #replaceDocument(doc: DocumentState): Promise<void> {
    this.comparedWith = null;
    this.trying.discard();
    // They name nodes of the workflow they were set in.
    if (this.doc && this.doc.path !== doc.path) this.debug.forget();
    this.doc = doc;
    this.scopePath = [];
    this.run = null;
    clearEmphasis();
    this.selection = [];
    this.imageSelection = null;
    this.pins = [];
    this.pinSelection = null;
    this.compareKey = null;
    this.#measures = {};
    this.layers = [];
    this.editTarget = null;
    this.diskConflict = false;
    this.notice = null;
    this.#recall();
    this.documentEpoch += 1;
  }

  #confirmDiscard(): Promise<boolean> {
    return this.bench.mayLeave(this);
  }

  /**
   * A connection drag started: ask the backend where it may end. A failure
   * only means no feedback; the connection itself is validated when made.
   */
  async beginConnection(node: NodeId, port: PortId, direction: PortDirection): Promise<void> {
    beginConnection(node, port, direction, this);
    try {
      setCandidates(node, port, await this.#backend.connectionCandidates(this.scope, node, port, direction));
    } catch {
      // Leave every port available.
    }
  }

  endConnection(): void {
    endConnection();
  }

  /**
   * Asks the backend what it makes of an expression draft. `null` if it
   * cannot say (the place no longer exists); the editor then shows nothing.
   */
  async checkExpression(target: ExpressionTarget, text: string): Promise<ExpressionCheck | null> {
    try {
      return await this.#backend.checkExpression(this.scope, target, text);
    } catch {
      return null;
    }
  }

  async newDocument(): Promise<void> {
    if (!(await this.#confirmDiscard())) return;
    await this.#inOrder(() => this.#guard(async () => this.#replaceDocument(await this.#backend.newDocument())));
  }

  /**
   * Opens `path` in the place of this document, or asks for a file when none is
   * given. A person opens files with `bench.open`, which gives each its own.
   */
  async open(path?: string): Promise<boolean> {
    if (!(await this.#confirmDiscard())) return false;
    const target = path ?? (await this.#backend.pickOpenPath());
    if (!target) return false;
    return this.#inOrder(() => this.#guard(async () => this.#replaceDocument(await this.#backend.openDocument(target))));
  }

  /**
   * Opens `path` with `patch` as one change that is not saved: the person
   * looks at it and decides. Refused when the file is no longer the one the
   * patch was written for.
   */
  applyPatch(patch: Patch): Promise<boolean> {
    return this.#inOrder(() => this.#guard(async () => this.#accept(await this.#backend.applyPatch(patch))));
  }

  async openWith(path: string, patch: Patch): Promise<boolean> {
    if (!(await this.#confirmDiscard())) return false;
    return this.#inOrder(() =>
      this.#guard(async () => {
        await this.#replaceDocument(await this.#backend.openDocument(path));
        this.#accept(await this.#backend.applyPatch(patch));
      }),
    );
  }

  /**
   * Starts a workflow from a template: a workflow file chosen as the
   * template is copied to a new file chosen next, which is opened. The
   * template itself is never written.
   */
  async newFromTemplate(): Promise<void> {
    if (!(await this.#confirmDiscard())) return;
    const files = await this.templateFiles();
    if (files) await this.startFrom(files.template, files.target);
  }

  async templateFiles(): Promise<{ template: string; target: string } | null> {
    const template = await this.#backend.pickOpenPath();
    if (!template) return null;
    const name = (template.split(/[\\/]/).pop() ?? 'workflow.ovflow.json').replace(/\.ovflow\.json$/, '');
    const target = await this.#backend.pickSavePath(`${name}-copy.ovflow.json`);
    return target ? { template, target } : null;
  }

  startFrom(template: string, target: string): Promise<boolean> {
    return this.#inOrder(() => this.#guard(async () => this.#replaceDocument(await this.#backend.newFromTemplate(template, target))));
  }

  async save(): Promise<void> {
    if (!this.doc) return;
    if (this.experimentOf !== null) return this.keepExperiment();
    if (this.doc.path === null) return this.saveAs();
    await this.#inOrder(() =>
      this.#guard(async () => {
        this.doc = await this.#backend.saveDocument(null);
        this.bench.versions.again();
      }),
    );
    // Another program changed the file: nothing was written. The person
    // decides between their version and the file's.
    if (this.error?.kind === 'externally_modified') this.diskConflict = true;
  }

  /** This copy of an experiment, back into its experiment file; what shows that experiment looks again. */
  async keepExperiment(): Promise<void> {
    const file = this.experimentOf;
    if (file === null) return;
    const kept = await this.#inOrder(() =>
      this.#guard(async () => {
        this.doc = await this.#backend.keepExperimentCopy();
      }),
    );
    if (!kept) return;
    for (const other of this.bench.documents) if (other.experiment.file === file) await other.experiment.reopen();
  }

  /**
   * Set when the document's file was changed by another program while
   * this window has unsaved edits, or a save was refused because of such a
   * change. Cleared by reloading, overwriting or dismissing.
   */
  diskConflict = $state(false);
  /** The file the document is compared with, when not its own as it was saved. */
  comparedWith = $state<string | null>(null);
  /** What that is called, when its name does not say it: `the last commit`. */
  comparedAs = $state<string | null>(null);

  /** The answer somebody is looking at; the graph marks the nodes it names. */
  differences = $state.raw<DocumentChanges | null>(null);

  /** What the document has that its saved file, or the file `other`, has not. */
  changes(other: string | null): Promise<DocumentChanges> {
    return this.#backend.documentChanges(other);
  }
  /** Asks for a workflow to compare with. */
  async compareWith(): Promise<boolean> {
    const other = await this.#backend.pickOpenPath();
    if (other !== null) this.compareTo(other);
    return other !== null;
  }
  compareTo(other: string, called: string | null = null): void {
    this.comparedWith = other;
    this.comparedAs = called;
  }

  /** A short message about something done for the person, such as a reload. */
  notice = $state<string | null>(null);

  /**
   * Asks the backend whether the file is still what the document was read
   * from (on window focus). Without unsaved edits a changed file is
   * reloaded; with them the person is asked.
   */
  async checkDisk(): Promise<void> {
    if (!this.doc || this.doc.path === null) return;
    let status: DiskStatus | null = null;
    await this.#guard(async () => {
      status = await this.#backend.diskStatus();
    }, 'disk');
    if ((status as DiskStatus | null)?.status !== 'modified') return;
    if (this.doc.dirty) {
      this.diskConflict = true;
      return;
    }
    await this.reloadFromDisk();
    this.notice = 'The file was changed by another program and has been reloaded. Undo shows the previous version.';
  }

  /** Shows the file's version; undo brings back the one that was shown. */
  async reloadFromDisk(): Promise<void> {
    await this.#inOrder(() =>
      this.#guard(async () => {
        this.#accept(await this.#backend.reloadDocument());
        this.diskConflict = false;
      }),
    );
  }

  /** Replaces the changed file with this window's version: the person's decision. */
  async overwriteDisk(): Promise<void> {
    await this.#inOrder(() =>
      this.#guard(async () => {
        this.doc = await this.#backend.saveDocument(null, true);
        this.diskConflict = false;
      }),
    );
  }

  /** Keeps working on this version; the next save asks again. */
  dismissDiskConflict(): void {
    this.diskConflict = false;
    if (this.error?.kind === 'externally_modified') this.error = null;
  }

  async saveAs(): Promise<void> {
    // A copy of an experiment is kept in its experiment file; what is worth it is applied to the workflow from there.
    if (this.experimentOf !== null) return this.keepExperiment();
    const target = await this.#backend.pickSavePath(this.doc?.path ?? null);
    if (target) await this.saveTo(target);
  }
  async saveTo(target: string): Promise<void> {
    await this.#inOrder(() =>
      this.#guard(async () => {
        this.doc = await this.#backend.saveDocument(target);
      }),
    );
  }

  /** A snapshot arrived: a subgraph that was open may be gone (undo, removal). */
  #accept(doc: DocumentState): void {
    this.doc = doc;
    const tried = this.trying.node;
    if (tried !== null && doc.workflow.nodes[tried] === undefined) this.trying.discard();
    // What is tried stands on a document that is another now.
    else if (tried !== null) this.trying.look();
    const known = this.scopePath.findIndex((id) => doc.workflow.subgraphs?.[id] === undefined);
    if (known >= 0) {
      this.scopePath = this.scopePath.slice(0, known);
      this.shownRun = this.shownRun.slice(0, known);
      this.selection = [];
    }
  }

  /** `command` as it applies to the graph of `scope`; what is about the whole workflow stays as it is. */
  scoped(command: EditCommand, scope: SubgraphId | null = this.scope): EditCommand {
    const whole =
      command.op === 'set_metadata' ||
      command.op === 'set_subgraph' ||
      command.op === 'remove_subgraph' ||
      command.op === 'duplicate_subgraph' ||
      command.op === 'add_operation' ||
      command.op === 'within';
    return scope === null || whole ? command : { op: 'within', subgraph: scope, command };
  }

  /** Adds a node with what connects it and the places of those that make room: one change. It is selected then. */
  async place(commands: EditCommand[], node: NodeId | null, moves: Record<NodeId, Position> = {}): Promise<boolean> {
    const added = await this.edit(commands, { moves });
    if (added && node !== null && this.current?.nodes[node] !== undefined) this.#choose(node);
    return added;
  }

  /** What names files, and what reads them. */
  readonly filePorts: FilePort[] = $derived(filePorts(this.catalog));

  /**
   * The commands that make input `port` of `node` read `file`. A resource is
   * checked by the service first, which fixes its version too; throws what is
   * wrong with it.
   */
  async fileBindings(node: NodeId, port: FilePort, file: string): Promise<EditCommand[]> {
    if (port.resource) {
      const { commands } = await this.#backend.referenceResource(file);
      return commands.flatMap((command) => (command.op === 'set_binding' ? [{ ...command, node }] : []));
    }
    return [{ op: 'set_binding', node, port: port.port, binding: { const: this.written(file) } }];
  }

  /** A file as the service writes it: from the folder of the workflow where it is inside it. */
  written(file: string): string {
    const folder = this.doc?.path?.replace(/[\\/][^\\/]*$/, '') ?? null;
    return (folder === null ? null : insideOf(folder, file)) ?? file;
  }

  /** Makes an input read a file: one change. A resource of another kind is refused, with the reason. */
  async readFile(node: NodeId, port: FilePort, file: string): Promise<boolean> {
    let commands: EditCommand[] | null = null;
    const scope = this.scope;
    const epoch = this.documentEpoch;
    const checked = await this.#guard(async () => {
      commands = await this.fileBindings(node, port, file);
    });
    // Another document or graph is shown by now.
    if (!checked || commands === null || epoch !== this.documentEpoch || scope !== this.scope) return false;
    return this.edit(commands);
  }

  /**
   * Sends one edit command, or several as one change; the returned
   * snapshot replaces the document. A command that edits a graph applies
   * to the graph that is shown, unless `unscoped`: commands the backend
   * made for a graph it names already (`replaceResource`).
   */
  async edit(command: EditCommand | EditCommand[], options: { unscoped?: boolean; moves?: Record<NodeId, Position> } = {}): Promise<boolean> {
    const scope = options.unscoped ? null : this.scope;
    const scoped = (one: EditCommand) => this.scoped(one, scope);
    const moves = options.moves ?? {};
    const document = this.documentEpoch;
    return this.#inOrder(async () => {
      // Meant for a document that is no longer open.
      if (document !== this.documentEpoch) return false;
      const edited = await this.#guard(async () => {
        const revision = this.doc?.revision ?? null;
        // Several commands are one change: one revision, one undo step.
        this.#accept(
          Array.isArray(command)
            ? Object.keys(moves).length > 0
              ? await this.#backend.applyEditsMoving(command.map(scoped), revision, scope, moves)
              : await this.#backend.applyEdits(command.map(scoped), revision)
            : await this.#backend.applyEdit(scoped(command), revision),
        );
        this.change.came('Changed', this.doc!.revision);
      });
      // The document changed without this window knowing: show what it is
      // now. The edit was not applied and the message says why.
      if (!edited && this.error?.kind === 'stale_revision') {
        const refused = this.error;
        await this.#guard(async () => this.#accept(await this.#backend.getDocument()));
        this.error = refused;
      }
      return edited;
    });
  }

  #changes: Promise<unknown> = Promise.resolve();

  /**
   * Runs changes of the document one after the other: edits, layout, saving,
   * opening another. Each is sent with the revision the one before it
   * produced, so that two edits made in quick succession are not taken for a
   * conflict, and no late answer brings back a document that was replaced.
   */
  #inOrder<T>(change: () => Promise<T>): Promise<T> {
    const result = this.#changes.then(change, change);
    this.#changes = result.catch(() => undefined);
    return result;
  }

  /**
   * Shows the graph of a subgraph, opened from the graph that is shown.
   * Opened from a `node` that ran it, the canvas shows that run: the first
   * one the report has, or the one that failed.
   */
  enterSubgraph(subgraph: SubgraphId, node: NodeId | null = null): void {
    if (this.doc?.workflow.subgraphs?.[subgraph] === undefined) return;
    this.bench.way.leaving();
    const here = this.scope === null ? [] : this.nestedRun ? this.shownRun : null;
    let steps: RunStep[] = [];
    if (node !== null && here !== null) {
      const nodes = here.length === 0 ? (this.run?.report.nodes ?? []) : (this.nestedRun?.nodes ?? []);
      const runs = nodes.find((report) => report.node === node)?.nested ?? [];
      const failed = runs.findIndex((run) => run.subgraph === subgraph && run.status !== 'completed');
      const index = failed >= 0 ? failed : runs.findIndex((run) => run.subgraph === subgraph);
      if (index >= 0) steps = [...here, { node, index }];
    }
    this.shownRun = steps;
    this.scopePath = [...this.scopePath, subgraph];
    this.selection = [];
    this.selectionEpoch += 1;
  }

  /** Goes back to an enclosing graph: 0 is the workflow's own. */
  leaveTo(depth: number): void {
    if (depth >= this.scopePath.length) return;
    this.bench.way.leaving();
    this.shownRun = this.nestedRun ? this.shownRun.slice(0, depth) : [];
    this.scopePath = this.scopePath.slice(0, depth);
    this.selection = [];
    this.selectionEpoch += 1;
  }

  /** Shows the graph a diagnostic or a result is about, selects the node and brings it into view. */
  focusIn(subgraph: SubgraphId | null, node: NodeId | null): void {
    this.bench.way.leaving();
    if (subgraph !== this.scope) {
      this.scopePath = subgraph === null ? [] : [subgraph];
      this.shownRun = [];
    }
    this.selection = node === null ? [] : [node];
    this.selectionEpoch += 1;
    this.sought = node;
  }

  /**
   * Shows one subgraph run of the last run — the graph of its subgraph
   * with the results of that run — and selects `node` in it, in view. No
   * steps: the workflow's own graph.
   */
  showRun(steps: readonly RunStep[], node: NodeId | null = null): void {
    const along = subgraphsAlong(this.run?.report ?? null, steps);
    if (!along) return;
    this.bench.way.leaving();
    this.scopePath = along;
    this.shownRun = [...steps];
    this.selection = node === null ? [] : [node];
    this.selectionEpoch += 1;
    this.sought = node;
  }

  /** Shows another run of the same node instead of the one that is shown. */
  showSiblingRun(index: number): void {
    const last = this.shownRun[this.shownRun.length - 1];
    if (!this.nestedRun || !last) return;
    const steps = [...this.shownRun.slice(0, -1), { node: last.node, index }];
    const run = runAt(this.run?.report ?? null, steps);
    // Another run of the node may be of another subgraph (the other branch).
    if (run) this.showRun(steps);
  }

  /** Adds a node that writes a state variable of the graph that is shown. */
  addSet(variable: VariableId, position: { x: number; y: number } | null = null): Promise<boolean> {
    return this.edit({ op: 'insert_node', id: null, node: { set: variable }, position });
  }

  /** Creates an empty subgraph and opens it. */
  async createSubgraph(id: SubgraphId): Promise<boolean> {
    if (this.doc?.workflow.subgraphs?.[id] !== undefined) {
      this.error = toBackendError({ kind: 'edit', message: `a subgraph named \`${id}\` already exists`, diagnostics: [] });
      return false;
    }
    const created = await this.edit({ op: 'set_subgraph', id, name: '', description: '' });
    if (created) this.enterSubgraph(id);
    return created;
  }

  /**
   * Copies a subgraph under the first free id `<id>_copy`, `<id>_copy_2`, …
   * and returns that id, or null when the backend refused.
   */
  async duplicateSubgraph(id: SubgraphId): Promise<SubgraphId | null> {
    const taken = this.doc?.workflow.subgraphs ?? {};
    let to = `${id}_copy`;
    for (let n = 2; taken[to] !== undefined; n++) to = `${id}_copy_${n}`;
    const name = taken[id]?.name;
    const copied = await this.edit({ op: 'duplicate_subgraph', from: id, to, name: name ? `${name} (copy)` : null });
    return copied ? to : null;
  }

  /**
   * Shows the node that uses a subgraph, in the graph it is in. The way
   * there follows the first use of each enclosing subgraph, as the
   * backend's function index lists them.
   */
  openUse(use: FunctionUse): void {
    const functions = this.doc?.functions ?? {};
    const path: SubgraphId[] = [];
    for (let scope = use.scope; scope !== null && !path.includes(scope); ) {
      path.unshift(scope);
      scope = functions[scope]?.used_by[0]?.scope ?? null;
    }
    this.leaveTo(0);
    for (const subgraph of path) this.enterSubgraph(subgraph);
    this.focusNode(use.node);
  }

  /**
   * Moves the selected nodes of the graph that is shown into a new
   * subgraph and puts a call of it in their place. The backend works out
   * the interface and refuses, without any change, what cannot be done.
   */
  async extractSelection(id: SubgraphId): Promise<boolean> {
    if (this.selection.length === 0) return false;
    const extracted = await this.edit({
      op: 'extract_subgraph',
      nodes: this.selection,
      subgraph: id,
      name: '',
      description: '',
      node: null,
      within: this.scope,
    });
    if (extracted) {
      this.selection = [];
      this.selectionEpoch += 1;
    }
    return extracted;
  }

  /**
   * Frames the selected nodes of the graph that is shown as a labelled
   * group. Layout only: the workflow and its revision stay as they are.
   */
  async groupSelection(label: string): Promise<string | null> {
    const graph = this.current;
    if (!graph || this.selection.length === 0) return null;
    const id = freshGroupId(graph.groups);
    const text = label.trim() || `Group ${id.slice(1)}`;
    await this.updateLayout({ op: 'set_group', id, group: { label: text, nodes: [...this.selection] } });
    return this.current?.groups[id] ? id : null;
  }

  /** Gives a group a frame colour (`null`: the default). */
  async setGroupColor(id: string, color: string | null): Promise<void> {
    const group = this.current?.groups[id];
    if (!group) return;
    await this.updateLayout({ op: 'set_group', id, group: { ...group, color: color ?? undefined } });
  }

  /** Adds a note to the canvas shown at `position` (canvas units); returns its id. */
  async addComment(position: { x: number; y: number }, text = 'Comment'): Promise<string | null> {
    const graph = this.current;
    if (!graph) return null;
    let n = 1;
    while (graph.comments[`c${n}`]) n += 1;
    const id = `c${n}`;
    await this.updateLayout({ op: 'set_comment', id, comment: { text, x: Math.round(position.x), y: Math.round(position.y) } });
    return this.current?.comments[id] ? id : null;
  }

  /** Changes (or with `null` removes) a note of the canvas shown. */
  async setComment(id: string, comment: CanvasComment | null): Promise<void> {
    await this.updateLayout({ op: 'set_comment', id, comment });
  }

  /** Removes a group; its nodes stay where they are. */
  async ungroup(id: string): Promise<void> {
    await this.updateLayout({ op: 'set_group', id, group: null });
  }

  /** Selects the nodes of a group. */
  selectGroup(id: string): void {
    const group = this.current?.groups[id];
    if (!group) return;
    this.selection = group.nodes.filter((node) => this.current?.nodes[node] !== undefined);
    this.selectionEpoch += 1;
  }

  /** Copies the selected nodes of the graph that is shown. */
  async copySelection(): Promise<boolean> {
    if (this.selection.length === 0) return false;
    const nodes = this.selection;
    const scope = this.scope;
    let copied = false;
    await this.#guard(async () => {
      this.clipboard = await this.#backend.copyNodes(scope, nodes);
      this.#pastes = 0;
      copied = true;
    });
    return copied;
  }

  /**
   * Pastes the clipboard into the graph that is shown, with fresh ids, as
   * one change (one undo step), and selects the pasted nodes.
   */
  async paste(): Promise<boolean> {
    const fragment = this.clipboard;
    if (fragment === null || Object.keys(fragment.nodes).length === 0) return false;
    const scope = this.scope;
    const step = 40 * (this.#pastes + 1);
    let commands: EditCommand[] = [];
    const prepared = await this.#guard(async () => {
      commands = await this.#backend.pasteCommands(scope, fragment, { x: step, y: step });
    });
    if (!prepared || commands.length === 0) return false;
    // The commands already name the graph they apply to (`within`).
    const pasted = await this.edit(commands);
    if (pasted) {
      this.#pastes += 1;
      this.selection = commands.flatMap(insertedNode);
      this.selectionEpoch += 1;
    }
    return pasted;
  }

  async undo(): Promise<void> {
    await this.#inOrder(async () => {
      if (!this.doc?.can_undo) return;
      await this.#guard(async () => {
        this.#accept(await this.#backend.undo());
        this.change.came('Undone', this.doc!.revision);
      });
    });
  }

  async redo(): Promise<void> {
    await this.#inOrder(async () => {
      if (!this.doc?.can_redo) return;
      await this.#guard(async () => {
        this.#accept(await this.#backend.redo());
        this.change.came('Redone', this.doc!.revision);
      });
    });
  }

  /** A change of node positions or of the viewport applies to the graph that is shown. */
  async updateLayout(update: LayoutUpdate): Promise<void> {
    const scope = this.scope;
    const canvas =
      update.op === 'move_nodes' || update.op === 'set_viewport' || update.op === 'set_collapsed' || update.op === 'set_group' || update.op === 'set_comment';
    const sent: LayoutUpdate = scope !== null && canvas ? { op: 'within', subgraph: scope, update } : update;
    const document = this.documentEpoch;
    await this.#inOrder(async () => {
      // Meant for a document that is no longer open.
      if (document !== this.documentEpoch) return;
      await this.#guard(async () => {
        this.doc = await this.#backend.updateLayout(sent);
      }, 'layout');
    });
  }

  /** Re-reads the document, which re-validates it, and shows the problems. */
  async validate(): Promise<void> {
    await this.#inOrder(() =>
      this.#guard(async () => {
        this.doc = await this.#backend.getDocument();
      }),
    );
    this.bottomTab = 'problems';
  }

  /**
   * Runs the workflow. A run while one is in progress starts only with
   * `restart`: the backend then stops the older run and never stores its
   * result (`superseded`), which is not an error. `automatic` runs keep the
   * bottom panel where it is.
   */
  async runWorkflow(
    options: { restart?: boolean; automatic?: boolean; debug?: { pauseAtStart: boolean; runTo?: Breakpoint | null } } = {},
  ): Promise<void> {
    if (this.running && !options.restart) return;
    const ticket = ++this.#runTicket;
    this.running = true;
    this.progress = null;
    this.stopping = false;
    const debug = options.debug ?? null;
    // A run shows its own results.
    if (!options.automatic) this.trying.discard();
    this.debug.active = debug !== null;
    this.debug.paused = null;
    if (debug) this.bottomTab = 'debug';
    // What the run has done so far, while it runs. Counts, not a fraction:
    // nothing knows how much is left. A debug run is also asked where it waits.
    const poll = setInterval(() => {
      void this.#backend.runProgress().then(
        (progress) => {
          if (this.running) this.progress = progress;
        },
        () => undefined,
      );
      if (debug) void this.debug.refresh().catch(() => undefined);
    }, RUN_POLL_MS);
    let superseded = false;
    const ok = await this.#guard(async () => {
      try {
        this.run = debug
          ? await this.#backend.debugWorkflow(this.debug.settings(debug.pauseAtStart), debug.runTo ?? null)
          : await this.#backend.runWorkflow(this.reuse || options.automatic === true);
      } catch (error) {
        if (toBackendError(error).kind !== 'superseded') throw error;
        superseded = true;
      }
    }, options.automatic ? 'automatic run' : null);
    clearInterval(poll);
    // A newer run owns the running state and will report its own result.
    if (superseded || ticket !== this.#runTicket) return;
    this.debug.active = false;
    this.debug.paused = null;
    this.debug.shownImage = null;
    this.running = false;
    this.runsEnded += 1;
    this.progress = null;
    this.stopping = false;
    // A workflow that cannot run has problems to show; a finished run has results.
    // What is being looked at (the debugger, the samples, the timings) stays.
    if (!options.automatic && ['problems', 'results'].includes(this.bottomTab)) this.bottomTab = ok ? 'results' : 'problems';
    if (ok) this.#keepImageSelection();
  }

  /** The resource file saved, checked or referenced last (ADR 0042). */
  resource = $state.raw<{ action: 'saved' | 'referenced'; info: ResourceInfo; node: NodeId; port: PortId | null } | null>(null);

  /** The file suffixes of every registered resource format. */
  resourceSuffixes = $derived<string[]>(
    [...this.types.values()].flatMap((type) => (type.resource?.loader ? [type.resource.suffix] : [])),
  );

  /**
   * Saves output `port` of `node` from the last run as resource files: the
   * person picks where; when files exist already, they are asked before
   * they are replaced. Generic: any type with a resource format.
   */
  async exportOutput(node: string, port: PortId, suffix: string): Promise<ResourceInfo | null> {
    // `node` is the node's path (`call/0/node` inside subgraph runs); the
    // file is named after the node itself.
    const path = await this.#backend.pickResourceSavePath(`${node.split('/').at(-1) ?? node}${suffix}`, suffix);
    if (path === null) return null;
    let info: ResourceInfo | null = null;
    await this.#guard(async () => {
      try {
        info = await this.#backend.exportOutput(node, port, path, false);
      } catch (error) {
        const failure = toBackendError(error);
        if (failure.diagnostics[0]?.code !== 'resource-exists') throw failure;
        if (!(await this.#backend.confirm(`Replace the existing files? ${failure.message}`, { action: 'Replace', danger: true }))) return;
        info = await this.#backend.exportOutput(node, port, path, true);
      }
    });
    if (info !== null) this.resource = { action: 'saved', info, node, port };
    return info;
  }

  /**
   * Adds the loader node of a saved resource file to the graph that is
   * shown, reading that file, as one change; the file is checked first.
   */
  async useResourceFile(chosen?: string): Promise<NodeId | null> {
    const path = chosen ?? (await this.#backend.pickResourcePath(this.resourceSuffixes));
    if (path === null) return null;
    let reference: Awaited<ReturnType<Backend['referenceResource']>> | null = null;
    const checked = await this.#guard(async () => {
      reference = await this.#backend.referenceResource(path);
    });
    if (!checked || reference === null) return null;
    const { commands, info, node } = reference;
    if (!(await this.edit(commands))) return null;
    this.resource = { action: 'referenced', info, node, port: null };
    this.selection = [node];
    return node;
  }

  /** Pins an image of the last run so that it outlives the next run. */
  async pinImage(handle: number, label: string): Promise<PinnedImage | null> {
    let pinned: PinnedImage | null = null;
    await this.#guard(async () => {
      pinned = await this.#backend.pinImage(handle, label);
      this.pins = [...this.pins, pinned];
    });
    return pinned;
  }

  async unpinImage(handle: number): Promise<void> {
    await this.#guard(async () => {
      await this.#backend.unpinImage(handle);
      this.pins = this.pins.filter((pin) => pin.info.handle !== handle);
      if (this.pinSelection === handle) this.pinSelection = null;
      if (this.compareKey === `pin:${handle}`) this.compareKey = null;
    });
  }

  async cancelRun(): Promise<void> {
    this.stopping = this.running;
    await this.#backend.cancelRun();
  }

  /** Image handles change with every run; re-resolve the selection by name. */
  #keepImageSelection(): void {
    const selected = this.imageSelection;
    const shown = (o: OutputView) => (o.port === selected?.port && o.image) || (o.images ?? []).some((i) => `${o.port}${i.path}` === selected?.port);
    if (selected && outputsAt(this.run, selected.node).some(shown)) return;
    this.imageSelection = null;
  }

  /**
   * Where the outputs of `node` of the graph that is shown are in the run
   * the canvas shows: its id at the top level, a path inside a subgraph
   * run; `null` when the canvas shows no run of this graph.
   */
  pathOf(node: NodeId): string | null {
    if (this.scope === null) return node;
    return this.nestedRun ? outputPath(this.shownRun, node) : null;
  }

  /** The outputs of `node` in the run the canvas shows. */
  outputsOf(node: NodeId): OutputView[] {
    // While a debug run waits in this graph: what it has computed so far.
    const paused = this.debug.outputsOf(node);
    if (paused !== null) return paused;
    return outputsAt(this.shownResults, this.pathOf(node));
  }

  /** Draws, or stops drawing, the overlays of one output over the image. */
  toggleOverlay(path: string, port: PortId): void {
    const key = valueKey(path, port);
    this.layers = this.layers.some((layer) => layer.key === key)
      ? this.layers.filter((layer) => layer.key !== key)
      : [...this.layers, newLayer(key, this.layers)];
  }

  /** Changes the visibility, style, group or lock of a layer. */
  setLayer(key: string, change: { visible?: boolean; style?: Partial<LayerStyle>; group?: string; locked?: boolean }): void {
    this.layers = this.layers.map((layer) =>
      layer.key === key
        ? {
            ...layer,
            visible: change.visible ?? layer.visible,
            style: { ...layer.style, ...change.style },
            group: change.group?.trim() ?? layer.group,
            locked: change.locked ?? layer.locked,
          }
        : layer,
    );
  }

  /** Shows or hides every layer of a group at once; each keeps its own visibility. */
  toggleGroup(group: string): void {
    this.hiddenGroups = this.hiddenGroups.includes(group) ? this.hiddenGroups.filter((g) => g !== group) : [...this.hiddenGroups, group];
  }

  /** Moves a layer up (positive) or down in the drawing order. */
  moveLayer(key: string, delta: number): void {
    this.layers = moveLayer(this.layers, key, delta);
  }

  /** Makes the overlays look as preset `name` says, in one gesture: a built-in one or one saved for this workflow. */
  applyOverlayPreset(name: string): void {
    const look = (BUILT_IN_PRESETS as readonly string[]).includes(name)
      ? builtInLook(name as BuiltInPreset, this.layers)
      : (this.overlayPresets.find((preset) => preset.name === name) ?? null);
    if (look === null) return;
    const copy = presetOf(name, look);
    this.layers = copy.layers;
    this.hiddenGroups = copy.hiddenGroups;
    this.overlayLabelsHidden = copy.labelsHidden;
    this.overlayOpacity = copy.opacity;
    this.overlayAlone = null;
    this.overlaysHidden = false;
  }

  /** Saves how the overlays look now as preset `name` of this workflow; false for an empty or built-in name. */
  saveOverlayPreset(name: string): boolean {
    const saved = savePreset(this.overlayPresets, presetOf(name, this.overlayLook));
    if (saved === null) return false;
    this.overlayPresets = saved;
    this.#remember();
    return true;
  }

  deleteOverlayPreset(name: string): void {
    this.overlayPresets = this.overlayPresets.filter((preset) => preset.name !== name);
    this.#remember();
  }

  removeLayer(key: string): void {
    if (this.overlayAlone === key) this.overlayAlone = null;
    this.layers = this.layers.filter((layer) => layer.key !== key);
  }

  /** Shows an image of the run in the viewer, and the viewer when it was put away. */
  showImage(selection: ImageSelection): void {
    this.imageSelection = selection;
    this.shell.viewer = true;
  }

  /** Shows the handles of a constant input in the image viewer; `null` stops. */
  editInImage(node: NodeId | null, port: PortId | null = null, type: Type | null = null): void {
    if (node !== null) this.shell.viewer = true;
    this.editTarget =
      node !== null && port !== null && type !== null ? { kind: 'input', scope: this.scope, node, port, type } : null;
  }

  /** Shows the handles of a variable's stored value in the image viewer. */
  editVariableInImage(id: VariableId, type: Type): void {
    this.shell.viewer = true;
    this.editTarget = { kind: 'variable', scope: this.scope, id, type };
  }

  /** The value of the edit target, as the document has it now. */
  editedValue = $derived.by<Literal | null>(() => {
    const target = this.editTarget;
    if (!target || target.scope !== this.scope) return null;
    if (target.kind === 'variable') {
      const variable = this.current?.variables?.[target.id];
      return variable && variable.scope !== 'execution' && variable.value !== undefined ? variable.value : null;
    }
    const tried = this.trying.valueOf(target.node, target.port, target.scope);
    if (tried !== undefined) return tried;
    const binding = this.current?.nodes[target.node]?.inputs?.[target.port];
    return binding && 'const' in binding ? binding.const : null;
  });

  /** Replaces the value of the edit target: one change, undone as one. */
  setEditedValue(value: Literal): Promise<boolean> {
    const target = this.editTarget;
    if (!target || target.scope !== this.scope) return Promise.resolve(false);
    if (target.kind === 'variable') {
      const variable = this.current?.variables?.[target.id];
      if (!variable) return Promise.resolve(false);
      return this.edit({ op: 'set_variable', id: target.id, variable: { ...variable, value } });
    }
    if (target.scope === null && this.trying.node === target.node) {
      this.trying.set(target.port, value);
      return Promise.resolve(true);
    }
    return this.setConstant(target.node, target.port, value);
  }

  /** Replaces the constant of an input: one change, undone as one. */
  setConstant(node: NodeId, port: PortId, value: Literal): Promise<boolean> {
    return this.edit({ op: 'set_binding', node, port, binding: { const: value } });
  }

  /** A node that was asked for elsewhere and is to be seen; the graph that shows it takes it. */
  sought = $state.raw<NodeId | null>(null);
  /** Only what belongs to the chosen node stands out: what it reads, and what reads it. */
  following = $state(false);
  /** That of the chosen node, while it is followed. */
  reach = $state.raw<{ node: NodeId; reads: ReadonlySet<NodeId>; readBy: ReadonlySet<NodeId> } | null>(null);

  async #follow(node: NodeId | null): Promise<void> {
    if (node === null) return void (this.reach = null);
    const { scope } = this;
    const found = await this.#backend.reach(scope, node).catch(() => null);
    if (!this.following || this.selectedNode !== node || this.scope !== scope) return;
    this.reach = found && { node, reads: new Set(found.reads), readBy: new Set(found.read_by) };
  }

  /** Shows what was seen before (`Way`), as it was seen. */
  stand(scope: SubgraphId[], run: RunStep[], selection: NodeId[], seen: AppModel['seen']): void {
    const known = scope.findIndex((id) => this.doc?.workflow.subgraphs?.[id] === undefined);
    this.scopePath = known < 0 ? scope : scope.slice(0, known);
    this.shownRun = known < 0 ? run : [];
    this.selection = selection.filter((id) => this.current?.nodes[id] !== undefined);
    this.selectionEpoch += 1;
    if (seen && seen.scope === this.scope) this.returned = seen;
  }
  /** What the canvas is to show again; the graph that shows it takes it. */
  returned = $state.raw<AppModel['seen']>(null);

  select(nodes: NodeId[]): void {
    const same =
      nodes.length === this.selection.length && nodes.every((id, i) => id === this.selection[i]);
    if (!same) this.selection = nodes;
  }

  /** Shows the graph a node is in (the workflow's, or a subgraph's) and selects it. */
  revealNode(subgraph: SubgraphId | null, node: NodeId): void {
    this.leaveTo(0);
    if (subgraph !== null) this.enterSubgraph(subgraph);
    this.focusNode(node);
  }

  /** Selects one node from outside the canvas (e.g. from the problems list). */
  focusNode(node: NodeId): void {
    this.bench.way.leaving();
    this.#choose(node);
  }
  #choose(node: NodeId): void {
    this.sought = node;
    this.selection = [node];
    this.selectionEpoch += 1;
  }

  dismissError(): void {
    this.error = null;
  }
}
