# Traces and debugging

What a run reports about what happened inside it, how much of it is kept,
and how the desktop application and the command line show it.

Tests: `crates/ov-engine/tests/loops.rs` (section "traces"),
`crates/ov-cli/tests/cli.rs`
(`a_nested_run_is_reported_as_a_tree_and_as_events_at_the_level_asked_for`),
`apps/desktop/src/lib/panels/trace.test.ts`, `apps/desktop/e2e/components.mjs`.

## The report is a tree

`ExecutionReport::nodes` has one `NodeReport` per node of the workflow's own
graph, in execution order. A structured operation (`call`, `if`, `match`,
`for_each`, `repeat`, `try`) lists in `nested` the subgraph runs it made;
each `NestedRun` has the subgraph, a `label` (`then`, `case binary`, `body`,
`fallback`) where the node could have run another, the `iteration` of a
loop, a status, a duration and again one `NodeReport` per node.

A node is therefore never identified by its id alone: the same node of a
subgraph appears once per call and per iteration, each time under the run
it executed in.

## Identity: events

`ov_engine::trace_events(&report)` (and `ov run --events --json`, schema
`openvision.trace`) walks the tree and returns a flat list, parents before
children:

| Field | |
| --- | --- |
| `id` | position in the list |
| `parent` | the run a node executed in, or the node that made a run; absent at the top |
| `kind` | `node` or `run` |
| `path` | unique in the report: `each`, `each[2]` (third iteration), `verdict[case every]`, `each[2]/judge[judge]/ok` |
| `depth` | number of runs around it |
| `node`, `node_type` / `subgraph`, `label`, `iteration` | what it is |
| `status` | `ok`, `failed`, `skipped` / `completed`, `failed`, `cancelled` |
| `inclusive_ns`, `exclusive_ns` | see below |
| `error` | of a failed node |
| `omitted` | runs of a node that completed and were not recorded |

A skipped node, the branch that was selected, every iteration, an error and
a cancelled run are all in this list. Writes of state variables are the
`set` nodes. There is no separate stream of events during the run; the
list is derived from the finished report.

## Time

- `duration` of a node is the time inside its `execute`. For a structured
  operation that **includes** the subgraphs it ran.
- `exclusive_duration` is that time **without** its subgraph runs: what the
  operation itself cost (gathering inputs, collecting results). For any
  other node the two are equal.
- For a run, events give the duration of the run and, as exclusive time,
  the run without its nodes: the engine's work in that subgraph.

Summing `exclusive_duration` over all nodes at all depths counts nothing
twice and stays below the total (`exclusive_time_counts_nothing_twice`).
Summing `duration` over all depths would count a loop body once per level.
`ExecutionReport::node_duration` sums the top level only.

Runs that are not recorded (below) are still subtracted: exclusive time
does not grow when the trace is cut.

## Levels

`RunOptions::trace.level`, `ov run --trace minimal|normal|debug`:

| Level | The report has |
| --- | --- |
| `minimal` | status, outputs, total duration, diagnostics; of the nodes and runs only those that failed |
| `normal` (default) | every node at every depth with status, times and error, within the bounds |
| `debug` | as `normal`, and `NodeReport::outputs`: a short text of every output value of every node, also inside subgraphs |

The result of a run does not depend on the level. The desktop application
runs at `debug`; the command line and test suites at `normal` unless told
otherwise.

There is no profiling level (resources, scheduling).

## Bounds

A trace is bounded whatever the workflow does:

| Bound | Default | |
| --- | --- | --- |
| `max_iterations_per_node` | 32 | iterations of one loop node that are recorded |
| `max_entries` (`--max-trace-entries`) | 20 000 | node entries inside subgraphs, over the whole run |
| `max_value_chars` | 120 | characters of a value text at level `debug` |
| `keep_nested_values` | off | keep the values of nodes inside kept subgraph runs (`NodeReport::values`, not serialized) |

A run that completes beyond a bound still executes; it is counted in
`nested_omitted` of its node, and reaching `max_entries` sets
`trace_truncated` on the report. **A run that fails is always recorded**,
so the way to an error is never cut.

Values in a trace are texts. An image appears as its description; no pixel
buffer is kept by a trace. The values of the nodes of the workflow's own
graph, which the desktop shows with previews, are held by the session for
the last run only (`RunView::node_outputs`) and released when the next run
is stored. The session also turns on `keep_nested_values`, so values inside
the subgraph runs the report keeps are available as
`RunView::nested_outputs`, keyed by their path (`call/0/load`); their
number is bounded like the report.

## Progress and cancellation

`RunOptions::progress` takes a `RunProgress`: two counters the run keeps up
to date, readable from another thread — nodes that started executing and
loop iterations that started. `Session::run_progress` adds the elapsed time
and whether cancellation was requested.

They are counts. A run does not know how many nodes a loop will still
execute, so there is no percentage and none is shown.

Cancellation is cooperative: the token is checked before every node and
every iteration, and a node that takes long has to poll it. A node that is
executing native code and does not poll is **not** interrupted; the run
ends when that node returns. A cancelled run has status `cancelled`, its
outputs are invalid, nothing catches it, and what nodes acquired is
released (`Node::end_run`).

## What a nested execution is given

A subgraph run shares with the run around it: the cancellation token, the
budget and its counters (operations, iterations, elapsed time), the
resources of the host, the base directory, the trace bounds and the
progress counters. It has its own: inputs (the values of the node's
ports), variables (a subgraph sees only its own), node instances and their
state (one per place in the workflow, kept across iterations of a loop, see
[control-flow.md](control-flow.md)), and its depth. Values are shared
(`Arc`), never copied, when they enter or leave a subgraph. The values of
an iteration are dropped before the next one starts; what a loop collects
are its outputs.

Nodes see none of this structure: a node gets its inputs and an
`ExecContext` with cancellation, base directory and resources, as before.

## On the command line

```sh
ov run workflow.ovflow.json                      # tree, with "(own …)" for operations
ov run workflow.ovflow.json --trace debug --json # openvision.run with value texts
ov run workflow.ovflow.json --events --json      # openvision.trace
ov run workflow.ovflow.json --trace minimal --json
```

## In the desktop application

- **Timings** is the trace as a tree: nodes, the runs of each operation,
  the nodes of each run, with Time (inclusive) and Own (exclusive), status,
  error kind, and the value texts. "+n not listed" marks runs that were
  only counted; a notice says when the trace was cut.
- Clicking a row shows it on the canvas: the graph of the subgraph with the
  status, time and values **of that run**, and the node selected.
- Opening a subgraph from a node that ran it shows that node's run — the
  one that failed if one did, the first otherwise — and so on inwards.
  The bar above the canvas names the run and offers the other runs of the
  node (iterations, attempts, the fallback).
- A node that failed inside a subgraph is listed under **Problems** with
  its place in the run (`each › iteration 2 › measured`); clicking it
  leads to that node in that run.
- A branching node marks the subgraph that ran; skipped nodes are marked.
- While a run executes, the status bar shows the counts above, and
  **Cancel** requests cancellation.

All of it is drawn from the report; the frontend follows `nested` and knows
no kind of operation.

## Not implemented

- Values of local variables as such. A variable computed by a node or an
  expression is visible through the nodes that read it; a state variable
  through its `set` nodes.
- Image previews of values inside subgraphs (texts only).
- Breakpoints, stepping, pausing. The engine has one hook during a run,
  `RunObserver::node_finished` for the nodes of the workflow's own graph;
  nothing can suspend a run.
- A stream of events while the run executes; progress is the two counters.
- A profiling level; memory or allocation figures.
- Interrupting a node that does not poll for cancellation.
