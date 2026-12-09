# Control flow

Control flow is expressed by **structured operations**: nodes that run
subgraphs ([subgraphs.md](subgraphs.md)) and decide which one runs, and how
often. There are no arbitrary cycles and no jumps; the graph of every
workflow and of every subgraph stays a DAG
([ADR 0019](adr/0019-structured-execution-model.md)).

Implemented: `if`, `match`, `for_each`, `repeat`, and — described in
[state-and-effects.md](state-and-effects.md) — `try` (handling a failure)
and `set` (writing a state variable).

Tests: `crates/ov-engine/tests/branches.rs`,
`crates/ov-session/tests/branches.rs`,
`branches_run_lazily_from_the_command_line_and_say_which_one_ran` (CLI),
`apps/desktop/src/lib/panels/subgraphs.test.ts`,
`apps/desktop/e2e/branches.mjs`; for loops `crates/ov-engine/tests/loops.rs`,
`crates/ov-session/tests/loops.rs`,
`loops_run_from_the_command_line_within_their_bounds` (CLI),
`apps/desktop/e2e/loops.mjs` and the example
`examples/width-tolerances`.

## What "lazy" means

A structured operation is one node of its graph. Its inputs are ordinary
inputs: whatever feeds them runs before the node does, whichever branch is
taken. What is lazy is the **inside** of the branches: the nodes of a
subgraph that is not chosen are not executed at all. They cannot fail, have
no effects, do not count against budgets, and stateful nodes inside keep
their state untouched.

So work that must only happen in one case belongs *inside* the branch, not
in front of the node.

This is the difference to the node `std.logic.select`, which picks one of
two values that have both been computed
(`select_computes_both_values_where_if_runs_one_subgraph`):

| | `std.logic.select` | `if` |
| --- | --- | --- |
| chooses between | two values | two subgraphs |
| the alternative not chosen | was computed; if computing it failed, the run failed | does not run |
| use for | cheap values without effects | work that is expensive, can fail, or has effects |

## `if`

```json
"safe": {
  "if": { "then": "divide", "else": "multiply" },
  "inputs": { "condition": { "expression": "@b != 0.0" },
              "a": { "input": "a" }, "b": { "input": "b" } }
}
```

- Input `condition` (`core.bool`) decides: `then` runs when it is true,
  `else` when it is false.
- `else` is optional. Without it nothing runs when the condition is false,
  and `then` must not have outputs (there would be no value for them).

## `match`

```json
"by_mode": {
  "match": { "type": "std.image.threshold_mode",
             "cases": [ { "when": "binary", "run": "multiply" } ],
             "default": "divide" },
  "inputs": { "value": { "input": "mode" } }
}
```

- `type` is the type of the input `value`: `core.bool`, `core.int`,
  `core.string` or an enumeration. Anything else is `type-mismatch`.
- `cases` are tried in order; `when` is a literal of that type (for an
  enumeration, the variant id). A literal that is not a value of the type is
  `unknown-case`; two cases with the same value are `duplicate-case`.
- `default` runs when no case matches. Without it the cases must cover the
  type: both booleans, or every variant of the enumeration. Integers and
  strings cannot be covered and always need a default. Otherwise:
  `match-not-exhaustive`, naming the missing variants.

Floats, optionals, lists and structures cannot be matched; compute a
boolean, an integer or an enumeration with an expression first.

## The ports of a branching node

The compiler derives them from the subgraphs the node names (definition ids
`core.if` and `core.match`; like `core.call` these name the operation and
are not registered node types).

**Inputs**: the selector (`condition` or `value`), then every input that any
branch declares, by id.

- A branch receives the inputs it declares and no others.
- An input that several branches declare must have the same type in all of
  them (`branch-input-mismatch`).
- A branch may declare the selector itself (`condition: core.bool`, or
  `value` of the matched type) and then receives it.
- The port has a default only if every branch that declares the input gives
  the same default. Otherwise it must be bound, because the caller could not
  know which default applies.

**Outputs**: every branch must declare exactly the same outputs, ids and
types (`branch-output-mismatch`). Whichever branch runs has to produce all
of them. No implicit conversion is applied between branches.

**Capabilities** are those of all branches together: a node that might have
effects has effects.

## Execution and reports

- Exactly one subgraph runs per execution of the node, or none for an `if`
  without `else` whose condition is false.
- `NodeReport::nested` of the node contains only the run that happened; its
  `label` says which it was: `then`, `else`, `case <value>` or `default`.
  `ov run` prints it as `[else: multiply]`. The absence of the other
  branches from the report *is* the record that they were skipped.
- Errors, cancellation, panics and budgets behave as for a call
  ([subgraphs.md](subgraphs.md#execution)): an error inside a branch fails
  the node and names its place (`again/choose/up/sum`).
- Every branch has its own node instances, created with the node; state in
  a branch persists across runs like any other state.
- Recursion through a branch is rejected like recursion through a call.

## Loops

A loop runs one subgraph, its **body**, several times in order on the
calling thread. There is no parallel iteration. Every loop states its bound
(`max_iterations`, required by the file format and at least 1): a loop
without one is not a workflow.

### `for_each`

```json
"each": {
  "for_each": { "body": "check_width", "item": "width",
                "carry": ["worst"], "keep": "ok", "max_iterations": 100 },
  "inputs": { "items": { "input": "widths" },
              "tolerance": { "input": "tolerance" } }
}
```

Runs the body once for every item of the input `items`.

| Field | Meaning |
| --- | --- |
| `body` | the subgraph |
| `item` | the input of the body that receives the item; `items` has the type `list` of its type |
| `index` | optional: an integer input of the body that receives the position, from 0 |
| `carry` | optional: values handed from one iteration to the next (below) |
| `keep` | optional: a boolean output of the body; the node gets an output `kept`, the items for which it was true |
| `max_iterations` | the longest list the loop accepts; a longer one fails the node with kind `budget` before anything runs |

### `repeat`

```json
"grow": {
  "repeat": { "body": "double", "carry": ["x"], "stop": "done", "max_iterations": 10 },
  "inputs": { "x": { "const": 1 } }
}
```

- Without `stop` the node has an integer input `count` and the body runs
  that many times. A negative count is `invalid_input`; one above
  `max_iterations` is `budget`.
- With `stop` (a boolean output of the body) there is no `count`: the body
  runs at least once, and again until that output is true. If it is still
  false after `max_iterations` runs, the node fails with kind `budget` — the
  loop did not converge, which is an invalid run and not a result.
- `index` and `carry` as for `for_each`.

### Ports of a loop

**Inputs**: `items` (or `count`), then the inputs of the body except the
ones the loop supplies itself (`item`, `index`). They are evaluated once,
before the first iteration, and every iteration receives the same values —
except carried ones.

**Outputs**, from the outputs of the body:

- a **carried** output keeps its type: the node publishes the value of the
  last iteration;
- every other output is **collected**: the node's output is a list with one
  element per iteration, in order (including the outputs named by `keep`
  and `stop`);
- `kept`, if `keep` is given.

A **carried** value is an input and an output of the body with the same id
and the same type. The first iteration reads the node's input of that name
(or the default the body declares), every later iteration reads what the
iteration before produced.

Map, filter and reduce are the three uses of these ports: collected outputs
map, `keep` filters, `carry` reduces. One loop may do all three, as
`examples/width-tolerances` does.

A loop that uses its body inconsistently is rejected with `invalid-loop` at
the node: `item`, `index`, `keep` or `stop` naming nothing or something of
the wrong type, a carried value without both sides or with different types,
`max_iterations` of 0, or a body that declares a port the loop needs for
itself (`items`, `count`, `kept`).

### Empty collections and zero iterations

Defined, not an error: nothing runs, the node succeeds, collected outputs
and `kept` are empty lists of their element type, and carried outputs are
their initial values (`an_empty_list_runs_nothing_and_gives_empty_lists_and_initial_values`).
Whether no items is acceptable is for the workflow to decide, for example by
comparing a count.

### Failure, cancellation and limits

- An iteration that fails fails the node; no later iteration runs and the
  node publishes nothing, not even the lists collected so far. The error
  path names the iteration: `row[1]/cells/step[1]/check`.
- Cancellation is checked before every iteration and before every node in
  the body.
- Besides its own bound a loop is subject to the budgets of the run
  ([subgraphs.md](subgraphs.md#budgets)): `max_loop_iterations` counts the
  iterations of all loops together, `max_collection_size` limits the list a
  loop accepts and every list a node produces, and `max_operations` counts
  the nodes of every iteration.
- The body has one set of node instances per loop node: a stateful node in
  the body keeps its state from one iteration to the next and across runs,
  until the executor is reset.

### Reports

`NodeReport::nested` has one run per iteration, numbered by `iteration`. A
report keeps at most `TraceOptions::max_iterations_per_node` of them per
loop node (default 32); the rest still run and are counted in
`nested_omitted`. An iteration that fails is always reported. `ov run`
prints `[check_width #2]` per iteration and a line for the omitted ones.

## Editing

| `op` | Fields |
| --- | --- |
| `insert_node` | `node` may be `{"if": …}` or `{"match": …}` as in the file |
| `replace_node` | `node`, `with` — replaces what the node is and its bindings; id, position and references by other nodes stay. This is how branches, cases and the matched type are changed |
| `add_operation` | `operation` (`if`, `match`, `for_each`, `repeat` or `try`), `within` (subgraph or `null`), optional `id`, optional `position` — adds the node together with new subgraphs named after it (`<node>_then`, `<node>_else`; for `match`, a boolean with `<node>_true` and `<node>_false`; for loops `<node>_body`, for `for_each` with a float input `item`, and bounds of 1000 and 100; for `try`, `<node>_body` and `<node>_fallback`). One undo step |

`Catalog::operations` (and `ov nodes --json`, key `operations`) lists the
kinds of structured operation with descriptions; `scaffold` says which ones
`add_operation` can create.

`DocumentState::bodies` lists, for every structured operation, the
subgraphs it can run and their roles (`then`, `else`, `case binary`,
`default`), so that a frontend shows and opens them without knowing the
kinds.

## In the desktop editor

- The library has a section "Control flow" with what the catalog marks as
  `scaffold`; adding one creates the node and its empty subgraphs.
- A branching node is drawn by the generic renderer from its derived
  definition and lists its subgraphs by role. A click on a row opens the
  subgraph. After a run the row that ran is marked.
- A loop shows how many iterations its last run ran (`×3`), including the
  ones the report does not list.
- The inspector's *Subgraphs* section changes which subgraph a node runs
  in each role, adds and removes optional roles (`else`, `fallback`,
  `default`) and adds and removes cases of a `match` by value, creating an
  empty subgraph in the same change when asked. It knows no kind of
  operation: what it offers is `DocumentState::body_choices`, and every
  change is `set_body`. *Runs after* edits `after` (`set_order`).
- Not available in the editor yet: changing the matched type and the
  fields of a loop (`item`, `index`, `carry`, `keep`, `stop`,
  `max_iterations`) or `attempts` of a `try`. These need `replace_node`,
  which programs, patches and tests use.
