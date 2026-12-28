// What a change did to the results, for the picture that is shown: the last one
// that was kept, or the one in the hand (docs/specifications, m9.4, 19, 24, 25).
// It is asked for after each run and never recomputed here; an answer for
// another run than the one shown is dropped. While `before` is so, everything
// shows what was there before, and nothing runs for it.
import type { Change } from '$lib/bindings/Change';
import type { LastChange } from '$lib/bindings/LastChange';
import type { NodeId } from '$lib/bindings/NodeId';
import type { OutputView } from '$lib/bindings/OutputView';
import type { PortId } from '$lib/bindings/PortId';
import type { RunDifference } from '$lib/bindings/RunDifference';
import type { RunView } from '$lib/bindings/RunView';
import { partName, sides } from '$lib/changes';
import { formatDuration } from '$lib/format';
import { inAWord, marksOf, outputChanges, type NodeMark, type OutputChange } from '$lib/graph/marks';
import type { AppModel } from './app.svelte';

/** How the document came to be as it is. */
export type Way = 'Changed' | 'Undone' | 'Redone';

export interface Line {
  /** What the results are: one word. */
  state: 'Before' | 'Preview' | 'Approximate' | 'Waiting' | 'Up to date' | Way;
  /** What changed. */
  what: string;
  /** What it did to the outputs of the workflow. */
  outputs: string;
  /** How long the results took. */
  took: string;
}

/** Outputs named in the line; the rest is counted. */
const NAMED = 3;
const some = (all: string[]) => (all.length > NAMED ? `${all.slice(0, NAMED).join(', ')}, ${all.length - NAMED} more` : all.join(', '));
const count = (n: number, one: string) => `${n} ${one}${n === 1 ? '' : 's'}`;

/** A change as it stands in a line: `dark.threshold 120 → 145`. */
export function told(change: Change): string {
  const place = `${change.function ? `${change.function}/` : ''}${change.id}${change.port ? `.${change.port}` : ''}`;
  const [one] = change.port === undefined ? [] : sides(change);
  // An input nothing was written at had what its node declares.
  if (one) return `${place} ${change.before === undefined ? 'default' : one.before} → ${change.after === undefined ? 'default' : one.after}`;
  return `${partName(change.part)} ${place} ${change.kind}`;
}

export class ChangeModel {
  readonly #app: AppModel;
  #answer = $state.raw<{ run: RunView; change: LastChange } | null>(null);
  #before = $state(false);
  #way = $state.raw<{ revision: number; way: Way } | null>(null);
  /** The change whose marks were put away: the run before it. */
  #seen = $state<number | null>(null);
  /** What it did is listed. */
  open = $state(false);

  constructor(app: AppModel) {
    this.#app = app;
  }

  /** The last kept change with both results; null: there is none, or it was put away. */
  readonly last = $derived.by<LastChange | null>(() => {
    const { run, runIsStale, debug } = this.#app;
    const answer = this.#answer;
    if (answer === null || answer.run !== run || runIsStale || debug.active) return null;
    return answer.change.before.run.revision === this.#seen ? null : answer.change;
  });

  /** A value is tried, or was just let go of and has not run yet. */
  readonly #look = $derived.by(() => (this.#app.trying.shown?.report ? this.#app.trying.shown : null));

  /** The difference that is told: of the look, else of the last change. */
  readonly difference = $derived<RunDifference | null>(this.#look ? (this.#look.difference ?? null) : (this.last?.difference ?? null));
  /** What changed, each thing by itself. */
  readonly changes = $derived.by<readonly Change[]>(() => (this.#look ? this.#app.trying.asChanges : (this.last?.changes ?? [])));
  readonly outputs = $derived.by<OutputChange[]>(() => (this.difference ? outputChanges(this.difference.differing, this.#app.types) : []));

  /** There is something to list. */
  readonly tellable = $derived(this.changes.length > 0 && (this.#look !== null || this.last !== null));

  /** Everything shows what was before. */
  get before(): boolean {
    return this.#app.trying.comparable ? this.#app.trying.before : this.#before && this.canShowBefore;
  }
  /** A change is there to be seen without. Before a run the results shown are those of before. */
  readonly canShowBefore = $derived.by(() => {
    const { trying, run, runIsStale, debug } = this.#app;
    return trying.comparable || this.last !== null || (run !== null && runIsStale && !debug.active);
  });

  /** Held or let go of. */
  hold(on: boolean): void {
    if (this.#app.trying.comparable) this.#app.trying.before = on;
    this.#before = on && this.canShowBefore;
  }

  /** The run from before the last change, while it is looked at. */
  readonly runBefore = $derived.by<RunView | null>(() => (this.before && !this.#app.trying.comparable ? (this.last?.before.run ?? null) : null));

  /** What an output was where it is another now; null: it is not, or nothing did. */
  was(node: NodeId, port: PortId): OutputView | null {
    if (this.before) return null;
    if (this.#look) return this.#app.trying.was(node, port);
    const difference = this.last?.difference.nodes.find((n) => n.node === node)?.outputs.find((o) => o.port === port);
    if (difference?.same !== 'changed') return null;
    return this.last?.before.run.node_outputs[node]?.find((o) => o.port === port) ?? null;
  }

  /** The nodes of the workflow's own graph that are not simply up to date. */
  readonly marks = $derived.by<ReadonlyMap<NodeId, NodeMark>>(() => {
    if (this.before || this.#app.debug.active) return new Map();
    const { trying, types } = this.#app;
    const look = this.#look;
    if (look === null) return this.last ? marksOf(this.last.difference, 'changed', types) : new Map();
    // Let go of, it is the document's: no preview any more.
    const how = look.level === 'approximate' ? 'approximate' : trying.kept ? 'changed' : 'preview';
    const marks = look.difference ? marksOf(look.difference, how, types) : new Map(trying.behind.map((node) => [node, { how: 'waiting', at: {} } as NodeMark]));
    if (look.difference === undefined) {
      for (const [node, outputs] of Object.entries(look.node_outputs)) {
        const at: NodeMark['at'] = {};
        for (const output of outputs ?? []) {
          const was = trying.was(node, output.port);
          const [a, b] = [inAWord(was?.value, types), inAWord(output.value, types)];
          if (a !== null && b !== null && a !== b) at[output.port] = { was: a, now: b, title: `Was ${a}, now ${b}` };
        }
        if (Object.keys(at).length > 0) marks.set(node, { how, at });
        else marks.delete(node);
      }
    }
    // The node in the hand shows a look also where it gives what it gave.
    if (trying.of !== null && how !== 'changed' && look.node_outputs[trying.of]) marks.set(trying.of, { how, at: marks.get(trying.of)?.at ?? {} });
    return marks;
  });

  /** The one line below the graph; null: nothing has run. */
  readonly line = $derived.by<Line | null>(() => {
    const { run, doc, runIsStale, trying } = this.#app;
    if (run === null || doc === null) return null;
    const took = formatDuration(this.#look ? this.#look.latency_ns : run.report.total_duration_ns);
    const what = this.changes.length === 0 ? '' : `${told(this.changes[0]!)}${this.changes.length > 1 ? `, ${this.changes.length - 1} more` : ''}`;
    if (this.before) return { state: 'Before', what, outputs: '', took: '' };
    if (this.#look && !trying.kept) {
      const state = this.#look.level === 'approximate' ? 'Approximate' : 'Preview';
      return { state, what, outputs: trying.problem !== null ? 'fails' : this.#did(), took };
    }
    const waiting = doc.waiting?.length ?? 0;
    if (runIsStale && waiting > 0) return { state: 'Waiting', what: `${count(waiting, 'node')} from before the change`, outputs: '', took: '' };
    if (this.last) return { state: this.#way?.revision === this.last.revision ? this.#way.way : 'Changed', what, outputs: this.#did(), took };
    const values = Object.entries(run.report.outputs).flatMap(([id, output]) => {
      const text = inAWord(output?.value, this.#app.types);
      return text === null ? [] : [`${id} ${text}${output?.unit ? ` ${output.unit}` : ''}`];
    });
    return { state: 'Up to date', what: '', outputs: run.report.status === 'completed' ? some(values) : '', took };
  });

  /** What the change did to the outputs, or that it did nothing to them. */
  #did(): string {
    const { difference } = this;
    if (difference === null) return '';
    const [was, is] = difference.statuses;
    if (is !== was && is !== 'completed') return `the run ${is}`;
    if (this.outputs.length > 0) return some(this.outputs.map((o) => o.short));
    if (difference.not_asked.length > 0) return `${count(difference.not_asked.length, 'output')} not computed`;
    if (difference.equal.length > 0) return 'no output changed';
    const nodes = difference.nodes.filter((n) => n.outputs.some((o) => o.same === 'changed')).length;
    return nodes > 0 ? `${count(nodes, 'node')} changed` : 'nothing changed';
  }

  /** Puts the marks away; what they are of stays as it is. */
  putAway(): void {
    this.#seen = this.last?.before.run.revision ?? null;
    this.#before = false;
    this.open = false;
  }

  /** The document came to be as it is this way: who changes it wants to see what that does. */
  came(way: Way, revision: number): void {
    this.#before = false;
    this.#way = { revision, way };
  }

  /** Another run is shown: asks what the change before it did. */
  async follow(run: RunView | null): Promise<void> {
    if (run === null) {
      this.#answer = null;
      this.#seen = null;
      this.#before = false;
      this.open = false;
      return;
    }
    const change = await this.#app.backend.lastChange().catch(() => null);
    // The document, or the run, is another by now.
    if (this.#app.run !== run) return;
    this.#answer = change !== null && change.revision === run.revision && change.inputs_revision === run.inputs_revision ? { run, change } : null;
  }
}
