# Milestone 2 — type system and programming foundations: specification

Status: done on Windows (roadmap, Milestone 2, rows 1–41).

## Goal

Give workflows a real type system and the means of programming with it,
without the engine knowing any concrete type.

## Deliverables by increment

- **M2.1 enums** registered through the SDK, rendered generically,
  validated and serialized by variant id.
- **M2.2 parameterized types and composites:** structured type expressions
  (`core.list<T>`, `core.optional<T>`), structures with fields and
  defaults, typed lists, explicit optionals (ADR 0013).
- **M2.3 generic nodes and inference:** type parameters with capability
  constraints, unification across connections, `type-conflict` and
  `unresolved-type-parameter` diagnostics, generic collection nodes.
- **M2.4 variables and bindings:** typed variables with explicit scope and
  lifetime, referenced by stable id (ADR 0015).
- **M2.5 expressions:** a small typed expression language, parsed and
  checked before execution, with tracked dependencies and extension
  functions (ADR 0016, [expressions.md](../expressions.md)).
- **M2.6 extension proof and demonstration:** the example extension uses
  every new SDK contract; `examples/dimensional-inspection` has passing,
  rejected and invalid cases.
- **M2.7 hardening:** format migrations with backups, preservation of
  unregistered types, run-time output checks, defined arithmetic failures,
  panic containment (ADR 0017), backend-judged connection compatibility.

## Out of scope

Tuples, maps, result types, type aliases, workflow-defined structures,
quantities and geometry (M4.1).
