// Trying values of a node without changing the workflow (docs/experiments.md):
// what is typed or dragged is sent as a preview, and the document stays as it
// is until the person keeps the values, which is one change. A quick look on
// a smaller picture comes first where the node allows it, the exact result
// when the values rest.
//
// A number pulled, or a field typed into, is the same for one value: it is in
// the hand (`hold`) and shown at once, over the picture too, and one change of
// the document when it is let go of (`letGo`).

import type { Binding } from '$lib/bindings/Binding';
import type { Change } from '$lib/bindings/Change';
import type { EditCommand } from '$lib/bindings/EditCommand';
import type { Literal } from '$lib/bindings/Literal';
import type { NodeId } from '$lib/bindings/NodeId';
import type { OutputView } from '$lib/bindings/OutputView';
import type { PortId } from '$lib/bindings/PortId';
import type { PreviewLevel } from '$lib/bindings/PreviewLevel';
import type { PreviewView } from '$lib/bindings/PreviewView';
import type { RunView } from '$lib/bindings/RunView';
import { toBackendError } from '$lib/backend/api';
import { graphOf } from '$lib/graph/projection';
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

/** A value that is being changed and not applied yet. */
interface Held {
  scope: string | null;
  node: NodeId;
  port: PortId;
  value: Literal;
  /** What the document had when it was taken. */
  was: Binding | undefined;
}

const asChange = (scope: string | null, node: NodeId, port: PortId, was: Binding | undefined, value: Literal): Change => ({
  part: 'parameter',
  kind: 'changed',
  ...(scope === null ? {} : { function: scope }),
  id: node,
  port,
  ...(was === undefined ? {} : { before: was }),
  after: { const: value },
});

export class TryModel {
  readonly #app: AppModel;
  /** The node being tried, in the workflow's own graph. */
  node = $state<NodeId | null>(null);
  values = $state.raw<Readonly<Record<PortId, Literal>>>({});
  #answer = $state.raw<PreviewView | null>(null);
  /** The node whose value was let go of, and the revision that made: what is shown belongs to it alone. */
  #after = $state.raw<{ node: NodeId; revision: number; change: Change } | null>(null);
  /** Nodes behind the one in the hand that were not computed for it, as far as the last exact answer said. */
  behind = $state.raw<readonly NodeId[]>([]);
  #held = $state.raw<Held | null>(null);
  /** A result is being computed. */
  pending = $state(false);
  /** Why there is no result for the values. */
  problem = $state<string | null>(null);
  /** While it is so, everything shows what the last run gave: what it was before. */
  before = $state(false);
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
  /** The result for the values as they are, if there is one. */
  readonly shown = $derived.by(() => {
    if (this.node !== null || this.#held !== null) return this.#answer;
    const after = this.#after;
    if (after === null || this.#app.doc?.revision !== after.revision || this.#app.run?.revision === after.revision) return null;
    return this.#answer;
  });
  /**
   * Nodes whose results the preview took as the last runs left them, without
   * running them again (docs/performance.md#results-used-again): a model before
   * the step that is tried, for one.
   */
  readonly reused = $derived((this.shown?.report?.nodes ?? []).filter((n) => n.cache?.outcome === 'reused').map((n) => n.node));
  /** The node what is shown is about. */
  readonly of = $derived(this.node ?? this.#held?.node ?? this.#after?.node ?? null);

  /** It is the document's now: what is shown is of a value that was let go of. */
  readonly kept = $derived(this.node === null && this.#held === null && this.#after !== null);
  /** What is tried, or was just let go of, as the changes it is. */
  readonly asChanges = $derived.by<readonly Change[]>(() => {
    const { node } = this;
    if (node !== null) return Object.entries(this.values).map(([port, value]) => asChange(null, node, port, this.#bound(null, node, port), value));
    const held = this.#held;
    if (held !== null) return [asChange(held.scope, held.node, held.port, held.was, held.value)];
    return this.#after === null ? [] : [this.#after.change];
  });

  #bound(scope: string | null, node: NodeId, port: PortId): Binding | undefined {
    const doc = this.#app.doc;
    return (doc ? graphOf(doc, scope) : null)?.nodes[node]?.inputs?.[port];
  }

  /** There is something to compare with: the run gave this node's results too. */
  readonly comparable = $derived.by(() => {
    const { run } = this.#app;
    return this.shown?.report !== undefined && run !== null && this.of !== null && (run.node_outputs[this.of]?.length ?? 0) > 0;
  });

  /** What the last run gave for an output that is previewed now; null: nothing is, or nothing did. */
  was(node: NodeId, port: PortId): OutputView | null {
    const shown = this.shown;
    if (!this.comparable || !shown?.node_outputs[node]) return null;
    return this.#app.run?.node_outputs[node]?.find((o) => o.port === port) ?? null;
  }

  begin(node: NodeId): void {
    this.discard();
    this.#app.error = null;
    this.node = node;
    this.#exactOnly = false;
  }

  /** The value the node is tried with, if it is another than the document's. */
  valueOf(node: NodeId, port: PortId, scope: string | null = null): Literal | undefined {
    const held = this.#held;
    if (held !== null && held.node === node && held.port === port && held.scope === scope) return held.value;
    return scope === null && this.node === node ? this.values[port] : undefined;
  }

  /**
   * A value in the hand. `look`: also ask what it does; only where a run has
   * been made, so that what comes before the node is known already.
   */
  hold(scope: string | null, node: NodeId, port: PortId, value: Literal, look: boolean): void {
    if (scope === null && this.node === node) return this.set(port, value);
    if (this.#held === null || this.#held.node !== node) this.#exactOnly = false;
    if (this.#held === null) this.#answer = null;
    const known = this.#held;
    const was = known !== null && known.scope === scope && known.node === node && known.port === port ? known.was : this.#bound(scope, node, port);
    this.#held = { scope, node, port, value, was };
    if (look && scope === null && this.node === null && this.#app.run !== null) this.look();
  }

  /** Nothing is in the hand any more, and nothing was changed. */
  drop(): void {
    if (this.#held === null) return;
    this.#held = null;
    if (this.node === null) this.#forget();
  }

  /** Let go of: one change. What it does stays in sight until something else happens. */
  async letGo(scope: string | null, node: NodeId, port: PortId, value: Literal): Promise<boolean> {
    if (scope === null && this.node === node) {
      this.#held = null;
      this.set(port, value);
      return true;
    }
    const looked = this.#held !== null && (this.#answer !== null || this.pending);
    // It stays in the hand until the document has it: the old value is not seen in between.
    const known = this.#held;
    const was = known !== null && known.scope === scope && known.node === node && known.port === port ? known.was : this.#bound(scope, node, port);
    const held: Held = { scope, node, port, value, was };
    this.#held = held;
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
    this.#next = null;
    this.#turn += 1;
    const applied = await this.#app.setConstant(node, port, value);
    if (this.#held !== held) return applied;
    const revision = this.#app.doc?.revision;
    this.#after = applied && looked && revision !== undefined ? { node, revision, change: asChange(scope, node, port, was, value) } : null;
    this.#held = null;
    if (this.#after !== null) void this.#ask('exact');
    else if (this.node === null) this.#forget();
    return applied;
  }

  #forget(): void {
    this.#turn += 1;
    if (this.#timer !== null) clearTimeout(this.#timer);
    this.#timer = null;
    this.#next = null;
    this.#answer = null;
    this.behind = [];
    this.before = false;
    this.#after = null;
    this.problem = null;
    if (this.pending) void this.#app.backend.cancelPreview().catch(() => undefined);
    this.pending = false;
  }

  set(port: PortId, value: Literal): void {
    if (this.node === null) return;
    this.values = { ...this.values, [port]: value };
    this.look();
  }

  /** Asks for a result of the values as they are now. */
  look(): void {
    // One who changes a value wants to see what it does.
    this.before = false;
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
    const held = this.#held;
    if (this.node === null) return held === null ? [] : [{ op: 'set_binding', node: held.node, port: held.port, binding: { const: held.value } }];
    const node = this.node;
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
    const [node, revision, turn] = [this.of, this.#app.doc?.revision, this.#turn];
    if (node === null || revision === undefined) return;
    this.#busy = true;
    this.pending = true;
    try {
      const view = await this.#app.backend.preview({ revision, level, node, changes: this.#commands(), inputs: {}, variables: {}, max_side: null, max_ms: null, compare: level !== 'approximate' });
      // A look at values that moved on is still the best there is while the
      // person drags; an exact result is only shown for the values it is of.
      if (this.of === node && (turn === this.#turn || level === 'approximate') && view.sequence > (this.#answer?.sequence ?? 0)) {
        this.#answer = view;
        if (view.difference) this.behind = view.difference.nodes.filter((n) => n.before.state === 'ran' && n.after.state === 'skipped' && n.after.why === 'not_requested').map((n) => n.node);
        this.problem = view.report ? failure(view) : null;
      }
    } catch (error) {
      const failed = toBackendError(error);
      // Overtaken answers are no news: a newer question is on its way.
      const overtaken = ['superseded', 'stale_revision', 'cancelled'].includes(failed.kind);
      if (level === 'approximate') this.#exactOnly ||= !overtaken && this.of === node;
      else if (this.of === node && turn === this.#turn && !overtaken) this.problem = failed.message;
    }
    this.#busy = false;
    const next = this.#next;
    this.#next = null;
    if (next !== null && this.of !== null) await this.#ask(next);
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
    if (this.node !== null) void this.#app.backend.cancelPreview().catch(() => undefined);
    this.node = null;
    this.values = {};
    this.#held = null;
    this.pending = false;
    this.#forget();
  }

  /** The last run with the outputs of the preview in the place of its own. */
  over(run: RunView | null): RunView | null {
    const shown = this.shown;
    if (!shown?.report || (this.before && this.comparable)) return run;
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
