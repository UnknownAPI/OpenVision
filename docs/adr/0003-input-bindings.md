# ADR 0003 — Unified input bindings instead of ports plus parameters

Status: accepted (2026-12-08)

## Context

Node editors commonly separate *ports* (connected by edges) from *parameters*
(edited in an inspector). The brief requires that a parameter can be a
constant, a connection, a variable reference, an expression, a recipe binding
or a published workflow input.

## Alternatives

1. Separate concepts: an edge list for ports and a constant map for
   parameters, later extended so that parameters can also be driven.
2. One concept: every input has exactly one *binding*, an enum of sources.

## Decision

Option 2. A node definition has inputs; a node instance maps each input to a
`Binding`: `const`, `connection` or `input` (workflow input) today. An
unbound input uses the definition's default or is an error. There is no
separate edge list; edges are the `connection` bindings.

## Consequences

- "An input has at most one source" holds structurally.
- New source kinds (variable, expression, recipe) are new enum variants, a
  format-version bump, and one more arm in the compiler.
- Any value can be driven by the graph or fixed in the inspector without the
  node author deciding in advance.
- Editors derive edges from bindings.
- There is no notion yet of a configuration-time-only parameter (one that
  must be constant so a node can prepare resources). If needed, it becomes a
  flag on the input definition checked by the compiler.

## Open questions

- Multi-input (variadic) ports.
