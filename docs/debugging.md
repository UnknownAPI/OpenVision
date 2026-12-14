# Debugging

A debug run is an ordinary run of the workflow that can pause. It is
executed by the same `Executor` as every other run (`ov-engine`,
`crates/ov-engine/src/debug.rs`); there is no second interpreter, nothing
is executed again to show a value, and nothing runs backwards.

## What can be done

| Action | Effect |
| --- | --- |
| Breakpoint *before* a node | The run waits when the node's inputs are ready and it has not executed. |
| Breakpoint *after* a node | The run waits when the node has executed successfully and its outputs are stored. |
| Pause | The run waits before the next node about to execute, at any depth. |
| Continue | Runs on to the next breakpoint, or to the end. |
| Step over | Waits before the next node of the same graph, or of a graph around it. A structured operation (call, branch, loop) runs its subgraphs without waiting, except at breakpoints inside them. |
| Step into | Waits before the next node, also inside a subgraph. |
| Step out | Waits before the next node of the graph around the current one; from the workflow's own graph it runs to the end. |
| Cancel | Ends the pause and the run at once; the run is cancelled and its outputs invalid, as for any cancelled run. |

A breakpoint names a node of the workflow's graph or of a subgraph
(`Breakpoint { subgraph, node, when }`); one in a subgraph holds in every
run of that subgraph — each call, branch and loop iteration. Breakpoints
can be changed while the run is running or paused. They belong to the
editor, not to the workflow file.

Steps only pause *before* nodes. *After* points are reached only by
breakpoints and by running to a node.

**Conditions.** A breakpoint may have a `condition`, an expression of the
language workflows use ([expressions.md](expressions.md)) over the outputs,
variables and inputs of its graph that have a value then, and an `iteration`
(from 0) of the innermost loop around it. A condition that cannot be evaluated
pauses and says why: it is never taken for false.

**Events.** `DebugSettings::events` pauses wherever a node fails (`failure`,
also where a `try` around it would go on), or where the workflow's own graph
publishes `false` (`rejection`): the part is rejected, the inspection is valid.

**Run to node.** `DebugControl::run_to(target)` goes on to a node of a
graph (before or after it) and pauses there once, as at a breakpoint that
is removed when reached (reason *run to*). Any pause before it, at a
breakpoint for instance, ends it. Given while paused, it resumes the run;
given with a new debug run, it is where that run first pauses (unless a
breakpoint comes first). If the run never reaches the node, it runs to its
end.

## What is shown while paused

`ov_engine::PausePoint` (in a frontend: `ov_session::PauseView`):

- the node and whether the run waits before or after it, and why
  (breakpoint, step, run to, pause);
- the frames: the structured operations, outermost first, whose subgraph
  runs the node is inside, with the body's role and the loop iteration;
- the values of the graph the node is in: every output of a node of that
  graph that has run so far in this run of the graph, in execution order,
  and its execution and state variables that hold a value (constants are
  those of the file). Images come with handles.

- the graphs around the paused one (`around`, outermost first, one per
  frame): their outputs and variables as they were when the structured
  operation started the subgraph run the pause is in — the values the
  callers had computed. The debugger keeps them only in a debug run: a
  snapshot (images shared, not copied) is taken when a structured
  operation starts.

**Watches** are expressions computed at every pause, at most 64: in the paused
graph, or the nearest around it that has the names. Each shows a value or why
there is none. They are typed, bounded and without effects, so looking changes
nothing. `DebugControl::evaluate` computes one at once.

Values of subgraph runs that have finished are not part of the pause. They are in the run's report when
the run ends, bounded by the trace limits like every report
(`docs/execution-model.md`). A value that has not been computed yet is not
shown; there is no value to show.

## Guarantees

- **One execution.** A paused node executes once, as it would without a
  debugger. Stepping does not re-run anything, so side effects and state
  changes happen exactly as in an ordinary run
  (`crates/ov-engine/tests/debugging.rs`).
- **One thing at a time.** Under the debugger a run does not work on several
  steps at once, also where it otherwise would: what a pause shows is all
  there is. Results are the same either way (ADR 0074); times are not.
- **A pause waits for the node.** Pausing and cancelling take effect between
  nodes. A native call that is under way is not interrupted; a node that looks
  at its cancellation token ends sooner.
- **Budgets.** Time spent waiting does not count against the run's
  duration budget and is excluded from node and total durations. Operation,
  iteration and depth budgets count as usual.
- **Cancellation.** A cancelled run ends its pause within a few
  milliseconds (the pause checks the cancellation token every 25 ms) and
  the paused node does not execute.
- **Invalid stays invalid.** A cancelled debug run is invalid and is never
  caught, as any cancelled run.

## Interfaces

- `ov-engine`: `RunOptions::debug` takes an `Arc<DebugControl>`
  (`DebugControl::new(breakpoints, pause_at_start)`), driven from any thread
  with `command`, `set_breakpoints` and `paused`.
- `ov-session`: `RunRequest::debug`; `Session::pause_view` presents a
  `PausePoint` with image handles (the previous pause's images are
  released; a finished run releases the last ones).
- Desktop (Tauri): `debug_workflow(breakpoints, pause_at_start, run_to)`
  returns the run when it ends; `debug_state`, `debug_command`,
  `set_breakpoints`, `debug_run_to(target)`; `cancel_run` stops it.
- Desktop editor: *Break before / after* in the inspector, or a dot at the
  corner of a node (F9 for the selected ones); the steps stand at the node
  that waits, the graph goes to it, also into a subgraph, and values that are
  new since the last pause are marked; *Debug* in the toolbar (Ctrl+F5; Ctrl+Shift+F5 or Shift+click
  pauses before the first node); continue (F8), step over (F10), step into
  (F11), step out (Shift+F11), pause; the paused node is outlined and
  marked; the *Debug* tab lists where the run waits, the frames, the values
  and the breakpoints. While paused in the graph the canvas shows, the
  inspector shows the paused values (*Paused run (so far)*). *Run to here*
  in the inspector runs to the node (starting a debug run if none is in
  progress). Images of the pause, of the paused graph and of the graphs
  around it, are listed in the image viewer (*Paused run*) and shown by
  *View* without pinning; they go when the pause ends. *Pin* keeps one
  beyond it. The graphs around are listed under *Around* in the Debug tab.
  An automatic recomputation never starts while a debug run is in progress.

## Not implemented

- Values of a graph around a paused one computed *after* it started the
  subgraph (none can be: it waits for the subgraph).
- Debugging from `ov` or the MCP server (both run without a debugger). Both can
  record a run and look at any moment of it ([recordings.md](recordings.md)).
- Setting conditions, events and watches in the desktop editor: its breakpoints
  are plain ones.
- Reverse execution or stepping back. Selecting an earlier trace event
  shows recorded values (the trace view); it never executes anything.
