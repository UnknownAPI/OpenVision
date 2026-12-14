// Debug execution (docs/debugging.md): breakpoints, pause and stepping in
// the one real run the backend executes. Nothing here executes anything:
// the backend pauses its worker thread at a node, this model shows where
// and with which values, and sends the person's commands.

import type { BreakWhen } from '$lib/bindings/BreakWhen';
import type { BreakEvent } from '$lib/bindings/BreakEvent';
import type { Breakpoint } from '$lib/bindings/Breakpoint';
import type { DebugCommand } from '$lib/bindings/DebugCommand';
import type { DebugSettings } from '$lib/bindings/DebugSettings';
import type { NodeId } from '$lib/bindings/NodeId';
import type { OutputView } from '$lib/bindings/OutputView';
import type { PauseView } from '$lib/bindings/PauseView';
import type { SubgraphId } from '$lib/bindings/SubgraphId';
import type { WatchView } from '$lib/bindings/WatchView';
import type { AppModel } from './app.svelte';

function same(a: Breakpoint, subgraph: SubgraphId | null, node: NodeId, when: BreakWhen): boolean {
  return (a.subgraph ?? null) === subgraph && a.node === node && a.when === when;
}

export class DebugModel {
  readonly #app: AppModel;
  /** Breakpoints of the editor; not part of the workflow file. */
  breakpoints = $state.raw<Breakpoint[]>([]);

  /** Another workflow is shown: what was set in the last one means nothing here. */
  forget(): void {
    this.breakpoints = [];
    this.watches = [];
  }

  /** What pauses a debug run wherever it happens. */
  events = $state.raw<BreakEvent[]>([]);
  /** Expressions computed at every pause. */
  watches = $state.raw<string[]>([]);
  /** What an expression typed while paused came to. */
  answer = $state.raw<WatchView | null>(null);
  /** A debug run is in progress (running or paused). */
  active = $state(false);
  /** Where the debug run waits; `null` while it runs or when none is in progress. */
  paused = $state.raw<PauseView | null>(null);
  /** The paused image the viewer shows (`pausedImages` key), until the pause ends. */
  shownImage = $state<string | null>(null);

  /**
   * Images of the pause: of the paused graph first, then of the graphs
   * around it (innermost first). Shown in the viewer without pinning; they
   * are released by the next pause.
   */
  pausedImages = $derived.by(() => {
    const paused = this.paused;
    if (!paused) return [];
    const graphs = [{ outputs: paused.node_outputs, depth: 0 }, ...[...paused.around].reverse().map((graph, i) => ({ outputs: graph.node_outputs, depth: i + 1 }))];
    return graphs.flatMap(({ outputs, depth }) =>
      Object.entries(outputs).flatMap(([node, views]) =>
        (views ?? []).flatMap((view) =>
          view.image ? [{ key: `paused:${depth}:${node}:${view.port}`, node, port: view.port, depth, info: view.image }] : [],
        ),
      ),
    );
  });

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
    await this.#follow();
  }

  clearAll(): void {
    this.breakpoints = [];
    void this.#follow();
  }

  /** What a debug run stops at and shows. */
  settings(pauseAtStart = false): DebugSettings {
    return { breakpoints: this.live, events: this.events, watches: this.watches, pause_at_start: pauseAtStart };
  }
  /** A debug run in progress follows at once. */
  async #follow(): Promise<boolean> {
    return this.active ? this.#app.attempt(() => this.#app.backend.setDebugSettings(this.settings())) : true;
  }

  /** Holds only where `condition` is true, or only in one iteration. Empty: always. */
  async limit(breakpoint: Breakpoint, condition: string, iteration: string): Promise<void> {
    const { condition: _, iteration: __, ...place } = breakpoint;
    const at = iteration.trim() === '' ? NaN : Number(iteration);
    const changed: Breakpoint = {
      ...place,
      ...(condition.trim() ? { condition: condition.trim() } : {}),
      ...(Number.isInteger(at) && at >= 0 ? { iteration: at } : {}),
    };
    this.breakpoints = this.breakpoints.map((b) => (b === breakpoint ? changed : b));
    await this.#follow();
  }

  async pauseOn(event: BreakEvent, on: boolean): Promise<void> {
    this.events = on ? [...this.events.filter((e) => e !== event), event] : this.events.filter((e) => e !== event);
    await this.#follow();
  }

  /** Watches an expression at every pause; one that cannot be read is refused. */
  async watch(text: string): Promise<boolean> {
    const expression = text.trim();
    if (expression === '' || this.watches.includes(expression)) return false;
    const before = this.watches;
    this.watches = [...before, expression];
    if (!(await this.#follow())) {
      this.watches = before;
      return false;
    }
    await this.refresh();
    return true;
  }
  async unwatch(expression: string): Promise<void> {
    this.watches = this.watches.filter((w) => w !== expression);
    await this.#follow();
  }

  /** Computes an expression where the run waits, once. It changes nothing. */
  async evaluate(text: string): Promise<void> {
    if (!this.paused || text.trim() === '') return;
    const pause = this.paused.sequence;
    await this.#app.attempt(async () => {
      const answer = await this.#app.backend.debugEvaluate(text.trim());
      if (this.paused?.sequence === pause) this.answer = answer;
    });
  }

  /** Starts a debug run; with `pauseAtStart` it waits before its first node. */
  start(pauseAtStart = false, runTo: Breakpoint | null = null): Promise<void> {
    return this.#app.runWorkflow({ debug: { pauseAtStart, runTo } });
  }

  /**
   * Goes on to `node` of the graph shown and pauses there once (before it
   * executes): resumes a paused run, or starts a debug run.
   */
  async runTo(node: NodeId, when: BreakWhen = 'before', subgraph: SubgraphId | null = this.#app.scope): Promise<void> {
    const target: Breakpoint = subgraph === null ? { node, when } : { subgraph, node, when };
    if (!this.active) {
      void this.start(false, target);
      return;
    }
    await this.#app.attempt(async () => {
      if (await this.#app.backend.debugRunTo(target)) {
        this.paused = null;
        await this.refresh();
      }
    });
  }

  /** Shows a paused image in the viewer (no pin). */
  showImage(key: string): void {
    this.shownImage = key;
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
    if (this.active) {
      const next = paused?.sequence !== this.#last;
      if (next) this.answer = null;
      if (paused && next) {
        this.#last = paused.sequence;
        this.#news(paused);
      }
      this.paused = paused;
      if (paused && next) this.#show(paused);
    }
    if (!this.paused) this.shownImage = null;
  }

  /** The pause shown last, and what it had computed. */
  #last: number | null = null;
  #known = new Set<string>();
  #graph = '';
  /** `node.port` of the values that were not there at the pause before, in the same graph. */
  fresh = $state.raw<ReadonlySet<string>>(new Set());

  #news(paused: PauseView): void {
    const now = new Set(Object.entries(paused.node_outputs).flatMap(([node, views]) => (views ?? []).map((view) => `${node}.${view.port}`)));
    const graph = JSON.stringify(paused.frames);
    this.fresh = graph === this.#graph && paused.sequence > 1 ? new Set([...now].filter((value) => !this.#known.has(value))) : new Set();
    this.#known = now;
    this.#graph = graph;
  }

  /** The graph the run waits in is shown, and the node in it; nothing is selected for the person. */
  #show(paused: PauseView): void {
    if (this.pausedSubgraph !== this.#app.scope) {
      this.#app.leaveTo(0);
      for (const frame of paused.frames) this.#app.enterSubgraph(frame.subgraph);
    }
    this.#app.sought = paused.node;
  }

  /** At the node itself: pauses before it, or not at all any more. */
  async mark(nodes: NodeId[]): Promise<void> {
    const set = nodes.filter((node) => this.at(node).length > 0);
    for (const node of set.length > 0 ? set : nodes) {
      if (set.length === 0) await this.toggle(node, 'before');
      else for (const when of this.at(node)) await this.toggle(node, when);
    }
  }

  /** Outputs of `node` computed so far, while paused in the graph shown. */
  outputsOf(node: NodeId): OutputView[] | null {
    if (!this.pausedHere || !this.paused) return null;
    return this.paused.node_outputs[node] ?? [];
  }
}
