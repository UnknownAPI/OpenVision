# Milestone 1 — first vertical slice: specification

Status: done (roadmap, Milestone 1, rows 1–27).

## Goal

Prove the architecture end to end with the smallest useful product: a
headless engine that loads a versioned workflow file, validates and executes
registered nodes on real images, and a desktop editor that edits and runs
the same file through the same backend.

## Deliverables

- **Backend (increment 1).** Cargo workspace with `ov-core` (ids, types,
  values, images, node contract, registry), `ov-engine` (workflow format,
  validation with structured diagnostics, dependency ordering and cycle
  detection, execution plan, execution with per-node timing and structured
  errors), `ov-std` (logic, arithmetic, image load / grayscale / threshold /
  count) and an independent example extension. `ov-cli` runs workflows,
  runs test suites with assertions and benchmarks.
- **Desktop (increment 2).** Tauri 2 + Svelte 5 application rendering node
  definitions from the backend catalog, a property inspector, diagnostics,
  execution with results and timings, and an image viewer fed by a binary
  transport (images never pass through JSON).

## Constraints established

Dependency direction `ov-core ← ov-engine ← ov-session ← applications`;
extensions depend on `ov-core` only; no node type is special-cased; images
are immutable and shared; workflow files are semantic only and versioned;
deterministic serialization. See [architecture.md](../architecture.md) and
ADRs 0001–0012.

## Out of scope

Typed composites, variables, expressions, subgraphs and control flow (M2,
M3); spatial concepts (M4); devices.
