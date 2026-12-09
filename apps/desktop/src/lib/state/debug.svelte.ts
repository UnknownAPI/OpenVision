// Debug execution (docs/debugging.md): breakpoints, pause and stepping in
// the one real run the backend executes. Nothing here executes anything:
// the backend pauses its worker thread at a node, this model shows where
// and with which values, and sends the person's commands.

import type { BreakWhen } from '$lib/bindings/BreakWhen';
import type { Breakpoint } from '$lib/bindings/Breakpoint';
import type { DebugCommand } from '$lib/bindings/DebugCommand';
import type { NodeId } from '$lib/bindings/NodeId';
import type { OutputView } from '$lib/bindings/OutputView';
import type { PauseView } from '$lib/bindings/PauseView';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { AppModel } from './app.svelte';

function same(a: Breakpoint, subgraph: SubgraphId | null, node: NodeId, when: BreakWhen): boolean {
  return (a.subgraph ?? null) === subgraph && a.node === node && a.when === when;
}

export class DebugModel {
  readonly #app: AppModel;
  /** Breakpoints of the editor; not part of the workflow file. */
  breakpoints = $state.raw<Breakpoint[]>([]);
  /** A debug run is in progress (running or paused). */
  active = $state(false);
  /** Where the debug run waits; `null` while it runs or when none is in progress. */
  paused = $state.raw<PauseView | null>(null);

  constructor(app: AppModel) {
    this.#app = app;
  }

  /** The subgraph of the paused node; `null` for the workflow's graph. */
  pausedSubgraph = $derived<SubgraphId | null>(this.paused?.frames.at(-1)?.subgraph ?? null);

  /** The run waits in the graph the canvas shows. */
  pausedHere = $derived.by(() => this.paused !== null && this.pausedSubgraph === this.#app.scope);

  /** Breakpoints whose node still exists; only those are sent. */
  live = $derived.by<Breakpoint[]>(() => {
    const doc = this.#app.doc;
    if (!doc) return [];
    return this.breakpoints.filter((b) => {
      const nodes = b.subgraph ? doc.workflow.subgraphs?.[b.subgraph]?.nodes : doc.workflow.nodes;
      return nodes?.[b.node] !== undefined;
    });
  });

  /** When breakpoints of `node` in the graph shown hold. */
  at(node: NodeId, subgraph: SubgraphId | null = this.#app.scope): BreakWhen[] {
    return this.live.filter((b) => (b.subgraph ?? null) === subgraph && b.node === node).map((b) => b.when);
  }

  /** Sets or clears a breakpoint; a debug run in progress follows at once. */
  async toggle(node: NodeId, when: BreakWhen, subgraph: SubgraphId | null = this.#app.scope): Promise<void> {
    const existing = this.breakpoints.some((b) => same(b, subgraph, node, when));
    this.breakpoints = existing
      ? this.breakpoints.filter((b) => !same(b, subgraph, node, when))
      : [...this.breakpoints, subgraph === null ? { node, when } : { subgraph, node, when }];
    if (this.active) await this.#app.attempt(() => this.#app.backend.setBreakpoints(this.live));
  }

  clearAll(): void {
    this.breakpoints = [];
    if (this.active) void this.#app.attempt(() => this.#app.backend.setBreakpoints([]));
  }

  /** Starts a debug run; with `pauseAtStart` it waits before its first node. */
  start(pauseAtStart = false): Promise<void> {
    return this.#app.runWorkflow({ debug: { pauseAtStart } });
  }

  /** Continues, steps or pauses the debug run. */
  async command(command: DebugCommand): Promise<void> {
    if (!this.active) return;
    await this.#app.attempt(async () => {
      if (await this.#app.backend.debugCommand(command)) {
        if (command !== 'pause') this.paused = null;
        await this.refresh();
      }
    });
  }

  /** Asks the backend where the run waits. */
  async refresh(): Promise<void> {
    if (!this.active) return;
    const paused = await this.#app.backend.debugState();
    if (this.active) this.paused = paused;
  }

  /** Outputs of `node` computed so far, while paused in the graph shown. */
  outputsOf(node: NodeId): OutputView[] | null {
    if (!this.pausedHere || !this.paused) return null;
    return this.paused.node_outputs[node] ?? [];
  }
}
