// Trying values of a node without changing the workflow (docs/experiments.md):
// what is typed or dragged is sent as a preview, and the document stays as it
// is until the person keeps the values, which is one change. A quick look on
// a smaller picture comes first where the node allows it, the exact result
// when the values rest.

import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Literal } from '$lib/bindings/Literal';
import type { NodeId } from '$lib/bindings/NodeId';
import type { PortId } from '$lib/bindings/PortId';
import type { PreviewLevel } from '$lib/bindings/PreviewLevel';
import type { PreviewView } from '$lib/bindings/PreviewView';
import type { RunView } from '$lib/bindings/RunView';
import { toBackendError } from '$lib/backend/api';
import type { AppModel } from './app.svelte';

/** Values rest this long before the exact result is computed. */
export const SETTLE_MS = 180;

/** Between what a value is tried: what its node declares, else around the document's. */
export function extent(value: Literal | null, range: { min?: number | null; max?: number | null } | null): [number, number] {
  const now = typeof value === 'number' ? value : 0;
  const around = Math.max(Math.abs(now), 1);
  const least = range?.min ?? Math.min(0, now - around);
  return [least, Math.max(range?.max ?? now + around, least + 1)];
}

export class TryModel {
  readonly #app: AppModel;
  /** The node being tried, in the workflow's own graph. */
  node = $state<NodeId | null>(null);
  values = $state.raw<Readonly<Record<PortId, Literal>>>({});
  shown = $state.raw<PreviewView | null>(null);
  /** A result is being computed. */
  pending = $state(false);
  /** Why there is no result for the values. */
  problem = $state<string | null>(null);
  /** Also compute what comes after the node. */
  further = $state(false);

  /** Counts changes; an answer for an earlier one is not shown. */
  #turn = 0;
  #busy = false;
  #next: PreviewLevel | null = null;
  #timer: ReturnType<typeof setTimeout> | null = null;
  /** The node cannot be shown on a smaller picture. */
  #exactOnly = false;

  constructor(app: AppModel) {
    this.#app = app;
  }

  readonly changed = $derived(Object.keys(this.values).length > 0);

  begin(node: NodeId): void {
    this.discard();
    this.#app.error = null;
    this.node = node;
    this.#exactOnly = false;
  }

  /** The value the node is tried with, if it is another than the document's. */
  valueOf(node: NodeId, port: PortId): Literal | undefined {
    return this.node === node ? this.values[port] : undefined;
  }

  set(port: PortId, value: Literal): void {
    if (this.node === null) return;
    this.values = { ...this.values, [port]: value };
    this.look();
  }

  /** Asks for a result of the values as they are now. */
  look(): void {
    this.#turn += 1;
    this.problem = null;
    if (this.#timer !== null) clearTimeout(this.#timer);
    if (!this.#exactOnly) void this.#ask('approximate');
    this.#timer = setTimeout(() => {
      this.#timer = null;
      void this.#ask(this.further ? 'downstream' : 'exact');
    }, SETTLE_MS);
  }

  #commands(): EditCommand[] {
    const node = this.node;
    if (node === null) return [];
    return Object.entries(this.values).map(([port, value]) => ({ op: 'set_binding', node, port, binding: { const: value } }));
  }

  /**
   * One question at a time. Values that change meanwhile replace what waits,
   * so that nothing obsolete is ever computed after them.
   */
  async #ask(level: PreviewLevel): Promise<void> {
    if (this.#busy) {
      this.#next = level;
      // What is computed now has been overtaken.
      if (level !== 'approximate') void this.#app.backend.cancelPreview().catch(() => undefined);
      return;
    }
    const [node, revision, turn] = [this.node, this.#app.doc?.revision, this.#turn];
    if (node === null || revision === undefined) return;
    this.#busy = true;
    this.pending = true;
    try {
      const view = await this.#app.backend.preview({ revision, level, node, changes: this.#commands(), inputs: {}, variables: {}, max_side: null, max_ms: null });
      // A look at values that moved on is still the best there is while the
      // person drags; an exact result is only shown for the values it is of.
      if (this.node === node && (turn === this.#turn || level === 'approximate') && view.sequence > (this.shown?.sequence ?? 0)) {
        this.shown = view;
        this.problem = view.report ? failure(view) : null;
      }
    } catch (error) {
      const failed = toBackendError(error);
      // Overtaken answers are no news: a newer question is on its way.
      const overtaken = ['superseded', 'stale_revision', 'cancelled'].includes(failed.kind);
      if (level === 'approximate') this.#exactOnly ||= !overtaken && this.node === node;
      else if (this.node === node && turn === this.#turn && !overtaken) this.problem = failed.message;
    }
    this.#busy = false;
    const next = this.#next;
    this.#next = null;
    if (next !== null && this.node !== null) await this.#ask(next);
    else this.pending = false;
  }

  /** Puts the values into the document: one change, one undo step. */
  async keep(): Promise<boolean> {
    const commands = this.#commands();
    if (commands.length > 0 && !(await this.#app.edit(commands, { unscoped: true }))) return false;
    this.discard();
    return true;
  }

  discard(): void {
    this.#turn += 1;
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
    this.#next = null;
    if (this.node !== null) void this.#app.backend.cancelPreview().catch(() => undefined);
    this.node = null;
    this.values = {};
    this.shown = null;
    this.problem = null;
    this.pending = false;
  }

  /** The last run with the outputs of the preview in the place of its own. */
  over(run: RunView | null): RunView | null {
    const shown = this.shown;
    if (!shown?.report) return run;
    const previewed = { revision: shown.revision, inputs_revision: run?.inputs_revision ?? 0, report: shown.report, node_outputs: shown.node_outputs, nested_outputs: {} };
    if (!run) return previewed;
    const known = new Set(run.report.nodes.map((n) => n.node));
    const more = shown.report.nodes.filter((n) => !known.has(n.node));
    return { ...run, report: { ...run.report, nodes: [...run.report.nodes, ...more] }, node_outputs: { ...run.node_outputs, ...shown.node_outputs } };
  }
}

function failure(view: PreviewView): string | null {
  const failed = view.report?.nodes.find((n) => n.status === 'failed');
  return failed?.error?.message ?? null;
}
