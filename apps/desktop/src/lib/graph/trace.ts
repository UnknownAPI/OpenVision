/**
 * Reading a run report as a tree: the nodes of the workflow's graph, the
 * subgraph runs of each structured operation, the nodes of each run.
 * Nothing here knows a kind of operation; it follows `nested`.
 */
import type { CacheOutcome } from '$lib/bindings/CacheOutcome';
import type { ExecutionReport } from '$lib/bindings/ExecutionReport';
import type { NestedRun } from '$lib/bindings/NestedRun';
import type { NodeError } from '$lib/bindings/NodeError';
import type { NodeId } from '$lib/bindings/NodeId';
import type { NodeReport } from '$lib/bindings/NodeReport';
import type { NotKept } from '$lib/bindings/NotKept';
import type { SubgraphId } from '$lib/bindings/SubgraphId';

/** One step into a report: the `index`-th subgraph run of `node`. */
export interface RunStep {
  node: NodeId;
  index: number;
}

export interface TraceRow {
  /** Unique within a report, e.g. `each[2]/judge[judge]/ok`. */
  path: string;
  kind: 'node' | 'run';
  depth: number;
  /** The steps to the run this row is, or to the run its node executed in. */
  steps: RunStep[];
  /** The graph the node is in, or the subgraph the run executed. */
  subgraph: SubgraphId | null;
  node: NodeId | null;
  title: string;
  detail: string;
  status: string;
  inclusiveNs: number;
  /** Without the children: a node without its runs, a run without its nodes. */
  exclusiveNs: number;
  /** Since the start of the whole run. */
  startedNs: number;
  /** When it could have started: from then on it waited for a thread or for its turn. */
  readyNs: number;
  /** The thread it ran on; `null` for a run, which is on those of its nodes. */
  thread: number | null;
  error: NodeError | null;
  /** Whether the row has rows below it. */
  expandable: boolean;
  expanded: boolean;
  /** Runs of a node that completed and are not in the report. */
  omitted: number;
  /** Whether the result was used again, when the run could do that. */
  reuse: { again: boolean; why: string } | null;
  /** Short texts of the output values, where the report has them. */
  outputs: [string, string][];
}

function qualifier(run: NestedRun, runs: readonly NestedRun[], index: number): string {
  const base =
    run.label != null && run.iteration != null
      ? `${run.label}#${run.iteration}`
      : run.label != null
        ? run.label
        : run.iteration != null
          ? String(run.iteration)
          : run.subgraph;
  const twin = runs.some(
    (other, at) => at !== index && (other.label ?? null) === (run.label ?? null) && (other.iteration ?? null) === (run.iteration ?? null),
  );
  return twin ? `${base}@${index}` : base;
}

const NOT_KEPT: Record<NotKept, string> = {
  effects: 'it has effects',
  state: 'it reads or changes a variable',
  not_deterministic: 'it may come out differently each time',
  unknown_input: 'an input cannot be recognised again',
  cheap: 'faster than looking it up',
  too_large: 'its result is too large to cache',
  file_in_motion: 'it read a file that has just been written',
};

/** Whether a node's result was used again, and if not, why. */
export function reuseText(cache: CacheOutcome | undefined): { again: boolean; why: string } | null {
  switch (cache?.outcome) {
    case undefined:
      return null;
    case 'reused':
      return { again: true, why: 'its inputs have not changed' };
    case 'invariant':
      return { again: true, why: 'the same in every iteration' };
    case 'first':
      return { again: false, why: 'it ran for the first time' };
    case 'input_changed':
      return { again: false, why: `changed: ${cache.ports.join(', ')}` };
    case 'step_changed':
      return { again: false, why: 'the node itself changed' };
    case 'file_changed':
      return { again: false, why: `${cache.file} changed` };
    case 'forgotten':
      return { again: false, why: 'its result was evicted from the cache' };
    case 'not_kept':
      return { again: false, why: NOT_KEPT[cache.reason] };
  }
}

/** What a run is to the node that ran it, for people. */
export function runTitle(run: NestedRun): string {
  const iteration = run.iteration != null ? `iteration ${run.iteration + 1}` : null;
  return [run.label, iteration].filter((part) => part != null).join(', ') || 'run';
}

/** The nodes at `steps`, and the run they executed in (`null` at the top). */
export function runAt(report: ExecutionReport | null, steps: readonly RunStep[]): NestedRun | null {
  let nodes: readonly NodeReport[] = report?.nodes ?? [];
  let run: NestedRun | null = null;
  for (const step of steps) {
    run = nodes.find((node) => node.node === step.node)?.nested?.[step.index] ?? null;
    if (!run) return null;
    nodes = run.nodes;
  }
  return run;
}

/** The subgraphs entered along `steps`, or `null` if the report has no such run. */
export function subgraphsAlong(report: ExecutionReport | null, steps: readonly RunStep[]): SubgraphId[] | null {
  const path: SubgraphId[] = [];
  for (let depth = 1; depth <= steps.length; depth += 1) {
    const run = runAt(report, steps.slice(0, depth));
    if (!run) return null;
    path.push(run.subgraph);
  }
  return path;
}

/** The runs next to the one at `steps`: all runs of the same node. */
export function siblingRuns(report: ExecutionReport | null, steps: readonly RunStep[]): NestedRun[] {
  const last = steps[steps.length - 1];
  if (!last) return [];
  const parent = runAt(report, steps.slice(0, -1));
  const nodes = steps.length === 1 ? (report?.nodes ?? []) : (parent?.nodes ?? []);
  return nodes.find((node) => node.node === last.node)?.nested ?? [];
}

/**
 * The rows of the trace, parents before children. Rows below a path in
 * `collapsed` are left out; runs are collapsed unless in `expanded`.
 */
export function traceRows(report: ExecutionReport | null, expanded: ReadonlySet<string>): TraceRow[] {
  const rows: TraceRow[] = [];
  const walk = (nodes: readonly NodeReport[], prefix: string, depth: number, steps: RunStep[], graph: SubgraphId | null) => {
    for (const node of nodes) {
      const path = `${prefix}${node.node}`;
      const runs = node.nested ?? [];
      const open = expanded.has(path);
      rows.push({
        path,
        kind: 'node',
        depth,
        steps,
        subgraph: graph,
        node: node.node,
        title: node.node,
        detail: node.node_type,
        status: node.status,
        inclusiveNs: node.duration_ns,
        exclusiveNs: node.exclusive_duration_ns ?? node.duration_ns,
        startedNs: node.started_ns ?? 0,
        readyNs: node.ready_ns ?? node.started_ns ?? 0,
        thread: node.thread ?? 0,
        error: node.error ?? null,
        expandable: runs.length > 0,
        expanded: open,
        omitted: node.nested_omitted ?? 0,
        reuse: reuseText(node.cache),
        outputs: Object.entries(node.outputs ?? {}).map(([port, text]) => [port, text ?? '']),
      });
      if (!open) continue;
      runs.forEach((run, index) => {
        const runPath = `${path}[${qualifier(run, runs, index)}]`;
        const runSteps = [...steps, { node: node.node, index }];
        const runOpen = expanded.has(runPath);
        const inside = run.nodes.reduce((sum, inner) => sum + inner.duration_ns, 0);
        rows.push({
          path: runPath,
          kind: 'run',
          depth: depth + 1,
          steps: runSteps,
          subgraph: run.subgraph,
          node: null,
          title: runTitle(run),
          detail: run.subgraph,
          status: run.status,
          inclusiveNs: run.duration_ns,
          exclusiveNs: Math.max(0, run.duration_ns - inside),
          startedNs: run.started_ns ?? 0,
          readyNs: run.started_ns ?? 0,
          thread: null,
          error: null,
          expandable: run.nodes.length > 0,
          expanded: runOpen,
          omitted: 0,
          reuse: null,
          outputs: [],
        });
        if (runOpen) walk(run.nodes, `${runPath}/`, depth + 2, runSteps, run.subgraph);
      });
    }
  };
  walk(report?.nodes ?? [], '', 0, [], null);
  return rows;
}

/** Every path that can be expanded, to open the whole trace at once. */
export function allPaths(report: ExecutionReport | null): Set<string> {
  let expanded = new Set<string>();
  // Each pass opens one more level; a report is a finite tree.
  for (;;) {
    const next = new Set(traceRows(report, expanded).filter((row) => row.expandable).map((row) => row.path));
    if (next.size === expanded.size) return next;
    expanded = next;
  }
}
