# Control flow

Control flow is expressed by **structured operations**: nodes that run
subgraphs ([subgraphs.md](subgraphs.md)) and decide which one runs, and how
often. There are no arbitrary cycles and no jumps; the graph of every
workflow and of every subgraph stays a DAG
([ADR 0019](adr/0019-structured-execution-model.md)).

Implemented: `if` and `match`. Loops, iteration over collections, state and
error handling are planned ([roadmap.md](roadmap.md)) and not described here
as if they existed.

Tests: `crates/ov-engine/tests/branches.rs`,
`crates/ov-session/tests/branches.rs`,
`branches_run_lazily_from_the_command_line_and_say_which_one_ran` (CLI),
`apps/desktop/src/lib/panels/subgraphs.test.ts`,
`apps/desktop/e2e/branches.mjs`.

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

## Editing

| `op` | Fields |
| --- | --- |
| `insert_node` | `node` may be `{"if": …}` or `{"match": …}` as in the file |
| `replace_node` | `node`, `with` — replaces what the node is and its bindings; id, position and references by other nodes stay. This is how branches, cases and the matched type are changed |
| `add_operation` | `operation` (`if` or `match`), `within` (subgraph or `null`), optional `id`, optional `position` — adds the node together with new empty subgraphs named after it (`<node>_then`, `<node>_else`; for `match`, a boolean with `<node>_true` and `<node>_false`). One undo step |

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
- Not available in the editor yet: changing which subgraphs a node runs,
  adding or removing cases of a `match`, changing the matched type. These
  need `replace_node`, which programs and tests use; the editor has no form
  for it.
