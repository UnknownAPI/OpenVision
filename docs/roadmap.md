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

### Desktop (increment 2) — done on Windows

"e2e" is `apps/desktop/e2e/foreground-ratio.mjs`, which drives the built
application (44 checks). It runs on Windows only; the application has not
been run on Linux or macOS, and the CI configuration has never been executed.

| # | Criterion | Status | Verified by |
| --- | --- | --- | --- |
| 20 | Tauri 2 application with Svelte 5 and shadcn-svelte | done | `pnpm tauri build --debug --no-bundle`; e2e starts the binary |
| 21 | Node editor rendering backend-provided definitions | done | `projection.test.ts`; e2e adds the example extension's Invert node, which has no frontend code |
| 22 | Property inspector | done | `panels.test.ts`; e2e edits the threshold constant and bindings |
| 23 | Validation diagnostics in the UI | done | `panels.test.ts`; e2e (Problems tab, status bar, focus on node) |
| 24 | Workflow execution from the UI | done | `ov-session` run tests; e2e runs the example off the UI thread |
| 25 | Display of node results and timings | done | e2e (Results and Timings tabs, node status) |
| 26 | Basic image viewer (binary transport, not JSON) | done | `images::tests::*`, `ov-desktop` `image_response` tests, `preview.test.ts`; e2e fetches `OVIM` bytes and gets 404 for a stale handle |
| 27 | The same saved workflow runs through CLI and desktop | done | e2e saves from the UI, runs `ov run` on the file and compares the outputs |

Known gaps after increment 2:

- Verified on Windows only. Native dialogs (Open, Save As, unsaved-changes
  confirmation) are not covered by automation; installers are not built or
  tested.
- One document at a time; no node grouping, comments or copy/paste.
- Layout changes (positions, viewport) are not part of undo.
- Only scalar constants (bool, int, float, string) can be edited in the
  inspector. Connection compatibility is checked when the connection is made,
  not while dragging.
- Runs cannot be cancelled and report no progress. Previews are unscaled
  RGBA with nearest-neighbour display; large images are not tiled.
- The frontend registries for custom node renderers, value editors, type
  inspectors and panels exist and are used by the built-ins, but no
  third-party contribution has exercised them, and extensions cannot ship
  frontend code yet.
- Extensions are linked at build time. `ov-cli` and the desktop shell link
  the example extension unconditionally, as a demonstration.
- No structured logging/tracing. Node panics are not contained.

Next: milestone 2, starting with enum parameters and parameterised types
(which the inspector and the ROI/overlay work both depend on), together with
a first run of the CI on Linux and macOS.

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
