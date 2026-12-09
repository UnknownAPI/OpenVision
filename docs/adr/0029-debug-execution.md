# ADR 0029: Debug execution pauses the real run

Status: accepted (Milestone 5)

## Context

The M5 specification asks for breakpoints before and after nodes, pause,
resume and stepping into, over and out of subgraphs, with the semantics of
ordinary execution, no second interpreter, no stepping by re-running the
workflow, no duplicated side effects, and working cancellation and budgets.

## Alternatives

1. **Re-run up to the target node** for each step. Simple, and wrong:
   stateful nodes and effects would run again and stateful results differ.
2. **Record a full trace and step through it** afterwards. Useful (the
   trace view does this) but it is history, not a paused run: breakpoints
   cannot change what happens next.
3. **A separate debug interpreter.** Two semantics to keep equal.
4. **Pause the executor's thread at hook points** (chosen). The executor
   asks a shared `DebugControl` before and after every node at every depth;
   when told to, it waits on a condition variable with everything computed
   so far in place.

## Decision

`RunOptions::debug: Option<Arc<DebugControl>>`. In `Executor::run_steps`,
before a node runs and after it succeeded, the executor calls
`DebugControl::reach` with the frames (the structured operations around
it), the node and a closure that collects the graph's values — called only
when the run actually pauses. A pause records a `PausePoint` and waits; a
command (`continue`, `step_over`, `step_into`, `step_out`, `pause`) decides
where the next pause is: a mode *pause before the next node at most `d`
frames deep*. The waiting time is added to `Shared::paused`, which the
duration budget and every duration subtract. A pause polls the cancellation
token every 25 ms; a cancelled pause skips its node.

Structured operations pass their frame (subgraph, role, iteration) to the
nested executor only when a debugger is attached, so ordinary runs pay one
`Option` check per node.

## Consequences

- One execution: side effects and state happen exactly once.
- No node or type is special-cased; the engine knows no node type.
- While paused, the run holds its worker thread, its leases and its
  memory. A frontend must let a person cancel a paused run.
- Values shown while paused are those of the paused graph; finished
  nested runs are in the report at the end.

## Open questions

- Run to node and conditional breakpoints (both fit the same hook).
- Debugging in `ov` and through MCP (needs an interactive protocol).
