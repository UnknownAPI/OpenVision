# Milestone 3 — visual programming, composition and control flow: specification

Status: done (roadmap, Milestone 3, rows 1–46; row 8 completed in M4.0).

## Goal

Make workflows composable and programmable at scale while keeping execution
bounded, ordered and inspectable, and every edit available to programs and
agents as well as people.

## Deliverables by increment

- **M3.1 subgraphs and nested execution:** typed reusable subgraphs, called
  any number of times, nested, with isolated scope and recursion detection
  ([subgraphs.md](../subgraphs.md)).
- **M3.2 lazy conditionals and match:** branches as structured node kinds,
  only the taken branch runs ([control-flow.md](../control-flow.md), ADR 0019).
- **M3.3 bounded loops and collection operations:** every loop has a bound
  in the file format; map, filter, reduce.
- **M3.4 state, effects, errors and budgets:** ordered state variables,
  effect ordering, nested error context, cancellation, run budgets
  ([state-and-effects.md](../state-and-effects.md)).
- **M3.5 transactions, patches and extract-subgraph:** atomic batches,
  revisions, dry runs, structured patches ([transactions.md](../transactions.md), ADR 0020).
- **M3.6 machine-readable CLI and compact projection:** `--json` contract,
  `inspect`, a derived read-only compact form ([machine-interface.md](../machine-interface.md)).
- **M3.7 traces and desktop debugging:** bounded traces that never drop the
  path to a failure ([tracing.md](../tracing.md)); `examples/component-inspection`.
- **M3.8 verification.**

## Out of scope

Spatial concepts (M4), breakpoints and stepping (M5), MCP adapter (A2/4.5).
