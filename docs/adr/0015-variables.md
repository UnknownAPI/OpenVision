# ADR 0015 — Workflow variables

Status: accepted (Milestone 2).

## Context

A workflow needs named values that several inputs share: a nominal
dimension, a tolerance, an inspection mode, an intermediate result that many
nodes read. Until now the only ways to share a value were a workflow input
(part of the public interface, supplied on every run) and a connection (a
wire on the canvas for each reader).

The specification asks for typed variables with an explicit scope and
lifetime, references that survive renaming, and variable bindings that
execute. It excludes control flow, loops and state machines from this
milestone.

"Variable" suggests assignment. In a dataflow graph without ordered side
effects, an assignable variable has no defined meaning: two nodes writing it
have no order, and a reader's result would depend on scheduling. Invariant 8
(capabilities are binding; side-effecting nodes are never reordered) would
have to carry the entire semantics of every workflow that uses one.

## Alternatives

1. **Mutable variables with read and write nodes.** Familiar from PLC and
   script languages. Needs an execution order that the graph does not
   express, or an implicit one (node id order, canvas position) that changes
   results when a node is renamed or moved. Rejected for this milestone; it
   belongs with explicit control flow.
2. **Variables as hidden nodes** (a variable is an identity node, a binding
   to it is a connection). No new engine concept, but scope and lifetime
   cannot be stated, a configuration value cannot be set from outside, and
   the file no longer says what the author meant.
3. **Only constants and workflow inputs** (no execution variables). Covers
   configuration, not naming an intermediate result.
4. **Single-assignment variables with a declared scope.** Chosen.

## Decision

A workflow has a `variables` map from `VariableId` to a declaration with a
type, a scope, and — depending on the scope — a value or a source:

| Scope | Value comes from | Lifetime | May change |
| --- | --- | --- | --- |
| `constant` | `value` in the workflow file | the workflow | by editing the workflow |
| `configuration` | the caller of a run; otherwise `value` (the default) | one run | between runs, never during one |
| `execution` | its `source` binding, evaluated at most once per run, when first read | one run | never |

- **No node writes a variable.** Every variable has exactly one definition.
  A run is therefore still a pure function of the workflow, its inputs, its
  configuration and the state of its stateful nodes; variables add names,
  not state.
- **Nothing survives a run.** Values that must persist between runs remain
  the business of stateful nodes, as before.
- **References use the identifier.** `{"variable": "<id>"}` is a binding
  like the other three. `name` is a display string that can change freely;
  changing the identifier is a rename of every reference (invariant 4).
- **A variable has a declared type**, so its readers are typed without
  looking at its source. The source is checked against the declared type
  afterwards and converted with the same implicit conversions as a
  connection.
- **Dependencies are transitive.** A node that reads a variable depends on
  every node the variable is computed from, directly or through other
  variables. The compiler orders the plan accordingly and reports a cycle
  through a variable as an ordinary `cycle`; variables defined in terms of
  each other are a `variable-cycle`.
- **Configuration is not a workflow input.** Inputs are the per-part data of
  an inspection (the image); configuration is what stays the same over many
  parts (a recipe). They are supplied through different channels
  (`RunOptions::variables`, `ov run --set`, `"variables"` in a test case, run
  values in the editor's layout file) so that a deployment can fix one and
  vary the other.
- **The file format stays at version 2.** Version 2 has not been released;
  `variables` is omitted when empty, so files written earlier in this
  milestone are unchanged.

The engine special-cases no node for any of this: variables are a workflow
concept handled by the compiler and the executor.

## Consequences

- Constants are folded into their readers at compile time. Configuration
  values are checked once at the start of a run. Execution variables are
  evaluated lazily and memoised; a failure is memoised too and fails every
  reader.
- An unused configuration variable without a default still has to be
  supplied: a missing configuration value is reported, not ignored.
- Removing a variable removes the node bindings to it (as removing a node
  removes its connections). A variable whose source disappears is kept and
  reported, so the declaration is not lost while the user repairs it.
- A variable cannot be published directly; published outputs still name a
  node output. `std.value.identity` gives a variable an output port.
- Accumulating state across runs (counters, running statistics) is not
  expressible with variables. That is deliberate.

## Open questions

- Mutable variables with ordered writes, once control flow exists
  (Milestone 3). The scope enum is where a further scope would be added.
- Variables shared between workflows of a project (a project manifest does
  not exist yet).
- Whether configuration values should be attachable to a named recipe file
  rather than passed one by one.
