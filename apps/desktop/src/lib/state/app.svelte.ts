// Application state. A thin, reactive projection of what the backend
// reports: the catalog, the current document snapshot and the last run.
// Nothing here computes workflow semantics.

import type { Catalog } from '$lib/bindings/Catalog';
import type { CatalogNode } from '$lib/bindings/CatalogNode';
import type { Diagnostic } from '$lib/bindings/Diagnostic';
import type { DocumentState } from '$lib/bindings/DocumentState';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { LayoutUpdate } from '$lib/bindings/LayoutUpdate';
import type { NodeId } from '$lib/bindings/NodeId';
import type { NodeTypeId } from '$lib/bindings/NodeTypeId';
import type { PortId } from '$lib/bindings/PortId';
import type { RunView } from '$lib/bindings/RunView';
import { toBackendError, type Backend, type BackendError } from '$lib/backend/api';
import { projectGraph, type Graph } from '$lib/graph/projection';

export type Theme = 'dark' | 'light';
/** `problems`, `results`, `timings`, or the id of a contributed panel. */
export type BottomTab = string;

export interface ImageSelection {
  node: NodeId;
  port: PortId;
}

export class AppModel {
  catalog = $state.raw<Catalog | null>(null);
  doc = $state.raw<DocumentState | null>(null);
  run = $state.raw<RunView | null>(null);
  running = $state(false);
  /** The most recent failed operation, shown until dismissed or superseded. */
  error = $state.raw<BackendError | null>(null);
  selection = $state.raw<NodeId[]>([]);
  imageSelection = $state.raw<ImageSelection | null>(null);
  bottomTab = $state<BottomTab>('problems');
  theme = $state<Theme>('dark');
  /** Increases whenever a different document becomes current. */
  documentEpoch = $state(0);
  /** Increases when something outside the canvas changes the selection. */
  selectionEpoch = $state(0);

  readonly #backend: Backend;

  constructor(backend: Backend) {
    this.#backend = backend;
  }

  get backend(): Backend {
    return this.#backend;
  }

  /** Node definitions by type id, as registered in the backend. */
  definitions = $derived.by(() => {
    const map = new Map<NodeTypeId, CatalogNode>();
    for (const node of this.catalog?.nodes ?? []) map.set(node.definition.id, node);
    return map;
  });

  /** What the canvas and the inspector draw, derived from backend state. */
  graph = $derived.by<Graph>(() =>
    this.doc ? projectGraph(this.doc, this.definitions, this.run) : { nodes: [], edges: [] },
  );

  diagnostics = $derived<Diagnostic[]>(this.doc?.diagnostics ?? []);
  errorCount = $derived(this.diagnostics.filter((d) => d.severity === 'error').length);
  warningCount = $derived(this.diagnostics.filter((d) => d.severity === 'warning').length);

  /** True when the workflow changed after the displayed run was computed. */
  runIsStale = $derived(
    this.run !== null && this.doc !== null && this.run.revision !== this.doc.revision,
  );

  selectedNode = $derived(this.selection.length === 1 ? (this.selection[0] ?? null) : null);

  async init(): Promise<void> {
    await this.#guard(async () => {
      this.catalog = await this.#backend.getCatalog();
      this.doc = await this.#backend.getDocument();
      this.run = await this.#backend.getLastRun();
      this.documentEpoch += 1;
    });
  }

  /** Runs an operation, recording a failure instead of throwing. */
  async #guard(operation: () => Promise<void>): Promise<boolean> {
    try {
      await operation();
      this.error = null;
      return true;
    } catch (error) {
      this.error = toBackendError(error);
      return false;
    }
  }

  #replaceDocument(doc: DocumentState): void {
    this.doc = doc;
    this.run = null;
    this.selection = [];
    this.imageSelection = null;
    this.documentEpoch += 1;
  }

  async #confirmDiscard(): Promise<boolean> {
    if (!this.doc?.dirty) return true;
    return this.#backend.confirm('The workflow has unsaved changes. Discard them?');
  }

  async newDocument(): Promise<void> {
    if (!(await this.#confirmDiscard())) return;
    await this.#guard(async () => this.#replaceDocument(await this.#backend.newDocument()));
  }

  /** Opens `path`, or asks the user for a file when none is given. */
  async open(path?: string): Promise<void> {
    if (!(await this.#confirmDiscard())) return;
    const target = path ?? (await this.#backend.pickOpenPath());
    if (!target) return;
    await this.#guard(async () => this.#replaceDocument(await this.#backend.openDocument(target)));
  }

  async save(): Promise<void> {
    if (!this.doc) return;
    if (this.doc.path === null) return this.saveAs();
    await this.#guard(async () => {
      this.doc = await this.#backend.saveDocument(null);
    });
  }

  async saveAs(): Promise<void> {
    const target = await this.#backend.pickSavePath(this.doc?.path ?? null);
    if (!target) return;
    await this.#guard(async () => {
      this.doc = await this.#backend.saveDocument(target);
    });
  }

  /** Sends one edit command; the returned snapshot replaces the document. */
  async edit(command: EditCommand): Promise<boolean> {
    return this.#guard(async () => {
      this.doc = await this.#backend.applyEdit(command);
    });
  }

  async undo(): Promise<void> {
    if (!this.doc?.can_undo) return;
    await this.#guard(async () => {
      this.doc = await this.#backend.undo();
    });
  }

  async redo(): Promise<void> {
    if (!this.doc?.can_redo) return;
    await this.#guard(async () => {
      this.doc = await this.#backend.redo();
    });
  }

  async updateLayout(update: LayoutUpdate): Promise<void> {
    await this.#guard(async () => {
      this.doc = await this.#backend.updateLayout(update);
    });
  }

  /** Re-reads the document, which re-validates it, and shows the problems. */
  async validate(): Promise<void> {
    await this.#guard(async () => {
      this.doc = await this.#backend.getDocument();
    });
    this.bottomTab = 'problems';
  }

  async runWorkflow(): Promise<void> {
    if (this.running) return;
    this.running = true;
    const ok = await this.#guard(async () => {
      this.run = await this.#backend.runWorkflow();
    });
    this.running = false;
    // A workflow that cannot run has problems to show; a finished run has results.
    this.bottomTab = ok ? 'results' : 'problems';
    if (ok) this.#keepImageSelection();
  }

  async cancelRun(): Promise<void> {
    await this.#backend.cancelRun();
  }

  /** Image handles change with every run; re-resolve the selection by name. */
  #keepImageSelection(): void {
    const selected = this.imageSelection;
    const outputs = this.run?.node_outputs ?? {};
    if (selected && outputs[selected.node]?.some((o) => o.port === selected.port && o.image)) return;
    this.imageSelection = null;
  }

  select(nodes: NodeId[]): void {
    const same =
      nodes.length === this.selection.length && nodes.every((id, i) => id === this.selection[i]);
    if (!same) this.selection = nodes;
  }

  /** Selects one node from outside the canvas (e.g. from the problems list). */
  focusNode(node: NodeId): void {
    this.selection = [node];
    this.selectionEpoch += 1;
  }

  /** Adds a node; without a position it is placed below the existing ones. */
  addNode(nodeType: NodeTypeId, position: { x: number; y: number } | null = null): Promise<boolean> {
    const placed = position ?? this.#freePosition();
    return this.edit({ op: 'add_node', node_type: nodeType, id: null, position: placed });
  }

  #freePosition(): { x: number; y: number } {
    const nodes = this.graph.nodes;
    if (nodes.length === 0) return { x: 40, y: 40 };
    const x = Math.min(...nodes.map((node) => node.position.x));
    const y = Math.max(...nodes.map((node) => node.position.y));
    return { x, y: y + 180 };
  }

  dismissError(): void {
    this.error = null;
  }

  setTheme(theme: Theme): void {
    this.theme = theme;
  }
}
