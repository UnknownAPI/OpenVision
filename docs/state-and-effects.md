# State, effects and failures

How a workflow changes a value, acts on the world outside the run, and
deals with something going wrong — and what the engine requires so that the
result does not depend on the order in which it happens to run nodes.

Decision record: [ADR 0019](adr/0019-structured-execution-model.md).
Tests: `crates/ov-engine/tests/state.rs`, `errors.rs`, `resources.rs`;
`crates/ov-session/tests/effects.rs`;
`state_handled_failures_and_effects_run_from_the_command_line` (CLI);
`examples/extensions/ov-ext-example/src/journal.rs`;
`apps/desktop/e2e/effects.mjs`; the example `examples/guarded-log`.

## State variables

A variable of scope `state` ([variables.md](variables.md)) is mutable.

```json
"variables": { "steps": { "type": "core.int", "scope": "state", "value": 0 } },
"nodes": {
  "count_begin": { "set": "steps", "inputs": { "value": { "expression": "steps + 1" } } },
  "count_end":   { "set": "steps", "after": ["count_begin", "guard"],
                   "inputs": { "value": { "expression": "steps + 1" } } }
}
```

- It is **read** like every variable: by a binding or in an expression.
- It is **written** by a `set` node: a structured operation
  (`{"set": "<variable>"}`) with one input `value` of the variable's type
  and one output `value`, the value written. A node may read and write the
  same variable (`steps + 1`): it reads first.
- **Scope**: the graph that declares it. A subgraph cannot see the state of
  the workflow or of another subgraph, and nothing outside can see its own;
  what has to cross goes through inputs and outputs.
- **Lifetime**: one execution of that graph. Every run of the workflow,
  every call of a subgraph and every iteration of a loop starts with the
  initial `value` again (`state_belongs_to_one_execution_of_its_graph`).
  Values that go from one iteration to the next are `carry`
  ([control-flow.md](control-flow.md#loops)); values that outlive a run
  belong to stateful nodes.
- A state variable is not a parameter: a run cannot set it from outside.

### The order must be stated

The engine runs the nodes of a graph in an order it derives from their
dependencies. Where two nodes do not depend on each other that order is an
implementation detail, so a value that changes must not be read or written
by two such nodes. The compiler therefore requires, for every state
variable:

- every **write** is ordered against every other read or write of the
  variable — by a connection (directly or through other nodes) or by
  `after`. Otherwise: `ambiguous-state-access`, once per pair of nodes,
  naming both. Reads need no order among themselves.
- a variable **without an initial value** has been written before it is
  read: a write must be ordered before the reader. Otherwise:
  `state-read-before-write`.
- an `execution` variable cannot read state (`invalid-variable`): it is
  computed once, when first asked for, so what it saw would depend on who
  asks first.
- `set` on a variable that is not `state` is `not-writable`; on one that
  does not exist, `unknown-variable`.

These are errors: the workflow does not compile, and there is no option to
run it anyway. Resolving one means stating the order
(`an_access_that_is_not_ordered_against_a_write_is_rejected`).

One limitation: the check runs on the nodes that could be scheduled. While
a node has another error (an unbound input, for example), its accesses are
reported only after that error is fixed.

If the node that writes fails, the write does not happen, and nodes ordered
after it are skipped like after any failed node.

## Effects

A node declares `side_effects` in its `Capabilities` when it changes
anything outside the run. A node that runs subgraphs has effects if a node
in one of them has.

- Nodes run one at a time, in the order of the plan, which is the same for
  every run of the same workflow. Effects therefore happen in a fixed order.
- If two nodes with effects are not ordered against each other, the
  workflow still compiles, with the warning `unordered-effects` at the
  later one: the order is fixed, but nothing in the workflow says it is the
  intended one, and an unrelated edit (a renamed node, a new connection)
  may change it. Stating the order with `after` or a connection removes the
  warning (`effects_without_a_stated_order_are_reported_and_run_in_a_fixed_order`).
- Effects are not undone. When a later node fails, when a `try` retries or
  falls back, when the run is cancelled: what was written stays written.
- Nothing is skipped or reordered for speed; there is no optimisation that
  touches nodes with effects.

This is a warning and not an error because existing workflows with two
effects would stop compiling; state, which is new, is strict.

### Resources

What an effect acts on is not named in the workflow. The application that
starts a run provides **resources** (`RunOptions::resources`,
`Session::set_resources`): shared objects, at most one per Rust type. A
node asks for the one it needs with `ctx.resource::<T>()`.

- A workflow cannot reach anything the host did not provide.
- Only nodes that declare `side_effects` reach resources. Any other node
  that asks gets an `internal` error (not recoverable) and nothing is acted
  on (`only_a_node_that_declares_side_effects_reaches_host_resources`). This
  is what lets automatic recomputation ignore the mere presence of host
  resources: a node that could act on one is a declared effect and blocks.
- If the resource is missing the node fails with kind `io`, which a `try`
  can handle (`a_run_without_the_resource_fails_in_a_way_a_workflow_may_handle`).
- Tests provide stand-ins.

### Cleanup

`Node::end_run` is called once after every run in which the node executed,
however the run ended — completed, failed, cancelled, stopped by a budget —
in the reverse of the order of first execution, including nodes inside
subgraphs, loops and branches (only those that executed). A node that
acquired something for the run (a session, a lock, a handle) releases it
there (`what_a_node_holds_is_released_however_the_run_ends`,
`nodes_inside_subgraphs_are_released_once_per_run`).

A cleanup that fails or panics does not change the result of the run and
does not stop the cleanup of the other nodes. It is reported in
`ExecutionReport::diagnostics` as the warning `cleanup-failed` at the node;
after a panic the node instance is discarded
(`a_failing_or_panicking_cleanup_is_reported_and_does_not_stop_the_others`).

### The example: a journal

`example.journal.append` in `examples/extensions/ov-ext-example` is the
node with an effect that proves this part of the SDK, with `ov-core` as its
only dependency. Its resource, `Journal`, is a list of strings in memory.
The node opens a session on the journal when it first executes in a run,
appends its input `entry`, and closes the session in `end_run`.

`ov run` and the desktop application provide a journal; `ov run` prints its
entries after the report (`journal:`). `ov test` does not provide one.

## Failures

A node fails with a kind (`NodeErrorKind`). Three kinds are conditions of
the inspection that a workflow may handle: `invalid_input`, `io`,
`processing`. Three are not, and nothing in a workflow can catch them:
`cancelled`, `budget`, `internal` (a bug, including a panic).

Unhandled, a failure makes the run **invalid**: status `failed`, outputs
that depended on the node `invalid`. That is not a rejected part — a
rejected part is a completed run whose result says no
(`an_assertion_that_does_not_hold_is_an_invalid_run_not_a_rejected_part`).

### Stating a condition

| Node | Use |
| --- | --- |
| `std.control.assert` | fails with a message when a condition is false; order nodes `after` it |
| `std.control.require` | passes a value on when a condition holds, fails otherwise; what uses the value can rely on the condition |
| `std.control.fail` | always fails; for the branch of an `if` or `match` that must not be reached |

`assert` and `require` fail with `invalid_input`, `fail` with `processing`.

### `try`

```json
"guard": {
  "try": { "body": "root", "fallback": "zero", "attempts": 3 },
  "inputs": { "value": { "input": "value" } }
}
```

Runs `body`. If it fails with a kind a workflow may handle:

1. it runs again, up to `attempts` times in total (1 if absent — this is
   the bound of the retry; there is no unbounded one). Every retry counts
   as a loop iteration of the run's budget, and cancellation is checked
   before each attempt;
2. then `fallback` runs, if given. It must declare the outputs of the body
   (`branch-output-mismatch` otherwise) and may declare a string input
   `error`, which receives what failed and where
   (`root/positive: no root of a negative value`);
3. without a fallback, or if the fallback fails too, the node fails with
   that failure.

**Ports**: the inputs of body and fallback together, by the rules of a
branching node ([control-flow.md](control-flow.md#the-ports-of-a-branching-node)),
without `error`; the outputs of the body; and, with a fallback, `recovered`
(`core.bool`): whether the fallback produced them. A workflow that must
tell a measured value from a substitute reads `recovered`.

`invalid-try` rejects `attempts` of 0, a body that declares an input
`error`, and an output named `recovered`.

What a failed attempt did stays done: its effects have happened and the
state of its nodes is what the failure left. A retry is therefore only
correct for a body that can be repeated.

**Report**: `nested` has every attempt, failed ones with status `failed`
and numbered by `iteration` when there is more than one, then the fallback
(`label` `body` / `fallback`). The node itself is `ok` when it recovered.

## Editing

- A state variable is declared with `set_variable` (scope `state`).
- A `set` node is inserted with `insert_node`
  (`{"set": "<variable>", "inputs": {…}}`); the variable must exist.
- `add_operation` with `try` creates the node with an empty body and an
  empty fallback.
- The order is stated with `set_order` or a connection.

In the desktop editor: the scope `State` in the variables section, with the
initial value and a button that adds a `set` node for the variable; `Try`
in the library; the node lists body and fallback and marks which ran. Not
available: editing `attempts`, and drawing `after` between nodes (the order
is stated through commands or connections).

## Not implemented

- State that persists across runs other than in stateful nodes.
- Catching by kind, rethrowing, or a `finally` subgraph.
- Transactions over effects (undoing what a failed attempt wrote).
- Delays or back-off between attempts.
- Parallel execution; the ordering rules are written so that it could be
  added without changing what a valid workflow computes.
