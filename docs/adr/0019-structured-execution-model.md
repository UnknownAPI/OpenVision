# ADR 0019 — Structured operations over nested graphs

Status: accepted (Milestone 3). Implementation status of each part is in
[roadmap.md](../roadmap.md); this record describes the model, not what is
finished.

## Context

Until Milestone 2 a workflow is one acyclic dataflow graph. Every node runs
once per run, in an order derived from data dependencies, and a failed node
makes its dependants skipped. That model cannot express reuse (the same
group of nodes in several places), conditional execution (a branch that must
not run), repetition, or anything whose meaning depends on order (writing
state, acting on the outside world).

Milestone 3 needs all of these without giving up what the dataflow model
guarantees: no ambiguity about what a value is, determinism, type checking
before execution, the difference between a rejected part and an invalid
inspection, and room for running independent pure work in parallel later.

## Alternatives

1. **Execution-token connections** (a second kind of wire that says "then
   run this", as in Unreal Blueprints). Flexible and familiar. It makes the
   graph a control-flow graph: loops become cycles, the value on a data wire
   depends on which tokens have fired, a node may run zero or many times
   with nothing in the graph structure saying so, and every analysis
   (types, effects, parallelism) has to reason about arbitrary control flow.
2. **A separate control-flow graph that invokes dataflow graphs** (a state
   machine or sequence chart on top). Keeps dataflow pure, but introduces a
   second language with its own editor, its own serialization and its own
   execution engine, and the interesting cases — a loop inside a branch
   inside a function — need the two to nest in each other anyway.
3. **A typed intermediate representation** (lower everything to basic
   blocks or SSA and execute that). The right tool for an optimising
   compiler and for runtime export. As the *model* it is the wrong level:
   users, the editor and agents would work on something else, and the
   semantics would be defined by a lowering that does not exist yet.
4. **Lazy dataflow** (demand-driven evaluation, so that an unselected
   `select` input is simply never computed). Elegant for pure values; it
   makes side effects depend on who happens to demand what, which is the
   opposite of what an inspection system needs.
5. **Structured operations containing nested graphs** (hierarchical graphs:
   the body of a branch or loop is itself an acyclic dataflow graph, as in
   LabVIEW structures or MLIR regions). Every graph stays acyclic; control
   flow exists only as a fixed set of operations whose behaviour is defined
   once.

## Decision

Alternative 5, in its smallest form: **the only thing a structured
operation can contain is a call of a subgraph.**

### One concept: the subgraph

A *subgraph* is a named graph with a typed interface, stored in the workflow
file: declared inputs, published outputs, local variables, nodes. It has the
same shape as a workflow and is compiled by the same compiler.

- A **visual function** is a subgraph. There is no second concept.
- A **subgraph instance** is a node whose operation is `call`. It has one
  input port per declared input and one output port per published output of
  the subgraph, and is otherwise an ordinary node: bound, connected, typed,
  timed and reported like any other.
- A **registered node** (from an extension) and a **registered function**
  (for expressions) are unchanged. A subgraph is not automatically an
  expression function: an expression must stay free of effects and bounded,
  which a graph does not promise.

Subgraphs are closed: a body sees its inputs and its own variables, nothing
of the caller. What a body needs is passed in; what it produces is passed
out. Recursion, direct or indirect, is rejected at compile time
(`recursive-subgraph`), so the instance tree of a workflow is finite and
known before execution. Subgraphs are not generic in this milestone; their
ports have concrete types.

### Structured operations

A node is either an instance of a registered node type or one of a fixed set
of structured operations defined by the engine. Each takes subgraphs as its
bodies:

| Operation | Bodies | Executes |
| --- | --- | --- |
| `call` | one | the subgraph, once |
| `if` | `then`, `else` | exactly one of them, chosen by `condition` |
| `match` | one per case, optional default | exactly one, chosen by a value of a finite or keyed type |
| `for_each`, `repeat` | one | the body once per element or count, in order, with loop-carried values, up to a declared maximum |
| `try` | body, fallback | the body; the fallback if the body failed recoverably |
| `set` | — | nothing: marks the point at which a mutable variable takes a new value |

These are language constructs, not library nodes. An extension cannot add
one in this milestone, because each of them changes what "executes" means
and the guarantees below depend on there being a known, small set. What an
extension can do is everything the bodies do.

To the rest of the system a structured operation looks like a node: the
compiler derives a node definition (ports and types) from the interfaces of
its bodies, and the executor runs it through the same step as any node. The
engine therefore has one compiler, one executor and one report format, and
a frontend draws structured nodes with the code it already has.

### Semantics

- **Evaluation order.** Within one graph: dependency order, ties broken by
  node identifier, exactly as before. A node runs after everything it reads
  and everything it is declared to run `after`.
- **Data dependencies** are bindings, connections and expression
  references. **Control dependencies** are the `after` list of a node: "run
  only after these nodes have succeeded". They carry no value. Both kinds
  are edges of the same acyclic graph. Nothing else — not canvas position,
  not insertion order — influences order where order matters (see effects).
- **Laziness** has one meaning: the body of a structured operation runs only
  if the operation selects it. The *inputs* of the operation are ordinary
  data dependencies and are computed before it, like those of any node. To
  make a computation conditional, put it inside the branch.
- **Scope.** A graph has its inputs, its variables and its nodes. A body is
  another graph. There is no access across the boundary in either
  direction.
- **Mutable state** exists in three explicit forms, and no other:
  1. *Loop-carried values*: named values a loop body receives and returns;
     the result of one iteration is the input of the next.
  2. *Mutable variables*: local to one graph, with an initial value. A
     `set` node gives the variable a new value. Every reader and every
     writer of one variable must be ordered relative to every writer by
     dependencies, or the graph is rejected (`ambiguous-state-access`). The
     order being total, the compiler resolves each read to the write it
     sees; at run time there is no shared cell, only values.
  3. *Node state*: a stateful registered node keeps what it kept before.
     Each instance in the instance tree has its own state, which lives
     across iterations and across runs until the executor is reset.
- **Side effects.** A node type declares whether it has side effects.
  Effectful nodes of one graph — including structured operations whose
  bodies contain any — must be totally ordered by dependencies
  (`unordered-effects` otherwise); the author adds `after` where data does
  not already order them. An effect in an unselected body does not happen.
  Compilation, validation, dry runs and previews execute nothing.
- **Errors.** A failed node makes its dependants skipped, as before. A body
  in which any node failed makes the operation that ran it fail, with the
  inner error and the path to it (subgraph, node, iteration). `try` runs
  its fallback for recoverable kinds only (`invalid_input`, `io`,
  `processing`); cancellation, budget violations and `internal` errors
  (contract violations, panics) always propagate.
- **Cancellation and budgets.** The token is checked before every node at
  every depth and before every iteration. A run has budgets (operations
  executed, nesting depth, duration checked at the same points); a loop has
  a mandatory maximum iteration count. Exceeding any of them is a failed
  run with kind `budget`, never a truncated result.
- **Resource lifetimes.** Values are immutable and shared. A body's
  intermediate values are dropped when the body returns; a loop keeps only
  what it carries and collects.
- **Future parallelism.** Nodes of one graph that are pure and unordered may
  run concurrently without changing any result, because effectful nodes are
  totally ordered and state has been resolved to values. The body of a
  `for_each` without carried values and without effects is a parallel map.
  Nothing parallel is implemented.

## Consequences

- Every graph remains a DAG; existing workflows are unchanged in meaning.
- A branch or loop body is always a named subgraph. Small bodies cost a
  definition each. Inline bodies would be an editor convenience over the
  same representation and are not planned yet.
- Laziness at the granularity of bodies means an input needed by only one
  branch is still computed. This is deliberate (one rule) and documented.
- Closed bodies mean values are passed explicitly. A body that needs ten
  values has ten inputs.
- The instance tree is static, so budgets, traces and error paths can name
  every executing node unambiguously.
- The workflow format gains a version (3) for subgraphs, structured
  operations, `after` and mutable variables.

## Addendum (M3.4): state, effects and failures

Decided while implementing; details in
[state-and-effects.md](../state-and-effects.md).

- **State lives for one execution of its graph.** Alternatives: state that
  persists across runs (rejected: a run would depend on the runs before it,
  which stateful nodes already allow where it is wanted, visibly in their
  capabilities), and state shared between a graph and its subgraphs
  (rejected: it would make a subgraph's result depend on something that is
  not in its interface). Accumulation across iterations is `carry`.
- **Unordered access to state is an error, unordered effects are a
  warning.** Both could be errors. State is new, so strictness breaks
  nothing. Nodes with `side_effects` existed before; making their order
  mandatory would reject workflows that were valid, for an order that is
  deterministic anyway. Open question: turning the warning into an error
  with a format version and a migration that inserts the current plan
  order as `after`.
- **A `set` is a node kind, not a registered node,** because writing a
  variable needs the engine (the variable belongs to the run, not to the
  node) and because the compiler has to see every write to check the order.
- **Failures are handled by kind, and only three kinds.** `try` catches
  `invalid_input`, `io` and `processing`. Cancellation and budgets are
  decisions about the run; `internal` is a bug. None of them may be turned
  into a result by a workflow.
- **Resources come from the host, by type.** A workflow that could name
  what it writes to could be pointed at anything; a host that provides
  resources decides what a run can reach. Open question: more than one
  resource of a type (two cameras), which needs names chosen by the host.
- **Cleanup is a method of the node (`end_run`), not a subgraph.** A
  `finally` construct would let workflows clean up; nodes that acquire
  things must release them whether or not the workflow author remembers.

## Open questions

- Generic subgraphs (type parameters on a subgraph interface).
- Subgraph libraries shared between workflow files; versioning of a shared
  definition against its callers.
- Inline (anonymous) bodies in the file format.
- Finer effect descriptions than one flag (which resource a node affects),
  so that unrelated effects need not be ordered.
- Extension-defined structured operations, and what contract would keep
  the guarantees above.
- A lowered, serializable plan for runtime export (alternative 3 as an
  implementation technique).
