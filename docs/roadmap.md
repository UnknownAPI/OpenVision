# Roadmap

Last updated: 2026-12-08.

## Milestone 1 — first vertical slice

Acceptance criteria and status. "Verified by" names the automated test or
command that proves the item.

### Backend (increment 1) — done

| # | Criterion | Status | Verified by |
| --- | --- | --- | --- |
| 1 | Cargo workspace with an engine independent of any GUI | done | `ov-engine` depends only on `ov-core`, serde, serde_json, thiserror |
| 2 | Versioned, serializable graph representation | done | `workflow::tests::*` |
| 3 | Stable node and port identifiers | done | `id::tests::*` |
| 4 | Extensible type registry | done | `registry::tests::*`, `extension_defined_types_flow_…` |
| 5 | Public node registration interface | done | `ov-std`, `ov-ext-example`, test extension in `engine.rs` |
| 6 | Graph validation and type checking | done | `reports_all_binding_errors_at_once` |
| 7 | Dependency ordering and cycle detection | done | `orders_nodes_…`, `detects_cycles_…` |
| 8 | Execution plan | done | `Plan`; `ov validate` prints the order |
| 9 | Real execution of registered nodes | done | `executes_with_defaults_…`, CLI tests |
| 10 | Structured results and errors | done | `failure_skips_dependents_…`, `a_failed_inspection_exits_1_…` |
| 11 | Per-node timing | done | `run_produces_published_outputs_and_node_timings` |
| 12 | Image ownership and metadata | done | `image::tests::*`, `grayscale_of_gray_shares_the_buffer` |
| 13 | Standard library: logic, arithmetic, image | done | 10 unit tests in `ov-std` |
| 14 | Independent example extension | done | `ov-ext-example` tests; used by the demo workflow |
| 15 | Graph saving and loading | done | `a_saved_workflow_reloads_and_executes_identically` |
| 16 | Declared inputs and published outputs | done | `workflow_inputs_use_defaults_…`, CLI tests |
| 17 | Headless CLI executing workflows | done | `crates/ov-cli/tests/cli.rs` |
| 18 | Headless workflow test with assertions | done | `test_command_runs_the_example_suite`, `…_fails_when_an_expectation_is_wrong` |
| 19 | Repeatable benchmark command | done | `bench_reports_statistics_for_every_node` |

### Desktop (increment 2) — not started

| # | Criterion | Status |
| --- | --- | --- |
| 20 | Tauri 2 application with Svelte 5 and shadcn-svelte | not started |
| 21 | Node editor rendering backend-provided definitions | not started |
| 22 | Property inspector | not started |
| 23 | Validation diagnostics in the UI | not started |
| 24 | Workflow execution from the UI | not started |
| 25 | Display of node results and timings | not started |
| 26 | Basic image viewer (binary transport, not JSON) | not started |
| 27 | The same saved workflow runs through CLI and desktop | not started |

Planned order for increment 2:

1. Verify toolchain: pnpm, Tauri 2 prerequisites, `@xyflow/svelte` against
   Svelte 5 (a throwaway spike before committing to it).
2. `ov-app` crate: an editing session API over the engine (load, save, apply
   edit command, compile, run, fetch output image) with no Tauri types, tested
   headlessly. Tauri commands become thin wrappers.
3. Layout sidecar file for node positions.
4. Image preview transport (Tauri custom protocol or binary IPC channel).
5. The UI: node library, graph editor, inspector, problems, results, viewer.

Known gaps in increment 1, to close during increment 2:

- No structured logging/tracing yet (the report is the only observability).
- Node panics are not contained.
- `ov-cli` links the example extension unconditionally, as a demonstration.
- No CI configuration.

## Milestone 2 — types and space

Parameterised types (lists, optionals, structs) and generic nodes; enum
parameters; geometry types; coordinate frames and transforms; fixtures;
units; interactive ROIs; overlays in the viewer.

## Milestone 3 — programming model

Subgraphs as reusable nodes; conditionals and bounded loops as explicit
constructs; variables with scopes; expressions; breakpoints and intermediate
value inspection; first optimisation passes gated by capabilities.

## Milestone 4 — data and validation

Project manifest and lockfile; datasets; dataset-driven validation with
classification and measurement statistics; image and geometry assertions;
performance baselines; reports.

## Milestone 5 — devices and runtime

Logical-device abstraction with virtual camera; async nodes; event-driven and
streaming execution; serializable plan and standalone runtime export; first
real camera and communication integrations.

## Milestone 6 — open extension modes

C ABI plugins, WebAssembly, external-process extensions, Python; frontend
extension points; extension registry.

## Rejected approaches

See the ADRs. In short: arbitrary JSON as the runtime value model; a separate
edge list alongside per-port parameters; mutable shared images; one crate per
conceptual subsystem from day one.
