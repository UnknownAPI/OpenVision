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
- Connection compatibility is checked when the connection is made, not
  while dragging.
- Runs cannot be cancelled and report no progress. Previews are unscaled
  RGBA with nearest-neighbour display; large images are not tiled.
- The frontend registries for custom node renderers, value editors, type
  inspectors and panels exist and are used by the built-ins, but no
  third-party contribution has exercised them, and extensions cannot ship
  frontend code yet.
- Extensions are linked at build time. `ov-cli` and the desktop shell link
  the example extension unconditionally, as a demonstration.
- No structured logging/tracing. Node panics were not contained (they are since Milestone 2, ADR 0017).

## Milestone 2 — type system and programming foundations

Complete on Windows; not verified on Linux or macOS, and the CI workflow has
never run (nothing has been pushed). Increments: M2.0 baseline and architecture · M2.1 enums ·
M2.2 parameterized types and composite values · M2.3 generic nodes and
inference · M2.4 variables and bindings · M2.5 expressions · M2.6 extension
proof and demonstration workflow · M2.7 hardening.

Status values: **done** (implemented and verified by the named evidence),
**partial** (what exists is verified, what is missing is stated),
**open** (not started). Verified on Windows only.

| # | Criterion | Status | Evidence / what is missing |
| --- | --- | --- | --- |
| 1 | Previous workflows load and execute correctly | done | the Milestone-1 file in `crates/ov-engine/tests/data/milestone-1/`: `a_milestone_1_file_is_migrated_without_losing_anything` (engine), `an_older_file_is_upgraded_in_memory_and_backed_up_on_the_first_save` (session), `a_milestone_1_workflow_runs_unchanged_and_gives_the_same_results` (CLI); the desktop e2e opens that file |
| 2 | Enum types can be registered through the public SDK | done | `std.image.threshold_mode` in `ov-std`, `example.flip_axis` in the example extension, `test.grade` in `tests/types.rs`; `enums_are_registered_with_derived_capabilities`, `invalid_enum_definitions_are_rejected` |
| 3 | Enum parameters render dynamically in the desktop application | done | `editors.test.ts` (standard, extension and test-only enums); e2e "enum input rendered from backend type metadata" |
| 4 | Enum values are validated and serialized correctly | done | `an_unknown_variant_is_a_compile_error_wherever_it_is_written`, `a_node_that_produces_an_undeclared_variant_fails_…`, `a_run_input_with_an_undeclared_variant_is_rejected`, `enum_constants_defaults_and_inputs_flow_as_typed_values`; e2e checks the saved variant id |
| 5 | Parameterized types have a structured representation | done | `Type` ([ADR 0013](adr/0013-structured-type-expressions.md)); `types::tests::*`, `type_expressions_are_checked_for_existence_and_arity` |
| 6 | Nested composite types are supported | done | `nested_composite_inputs_are_decoded_checked_and_published`, `nested_constants_decode_against_the_expected_type`; `generic_collection_nodes_resolve_and_execute_in_a_workflow` (list of floats → optional of float through standard nodes); nested editors and inspectors in `editors.test.ts` |
| 7 | Lists preserve type safety | done | `lists_reject_elements_of_another_type`, `a_list_is_not_implicitly_converted_element_by_element`, `value_checks_catch_malformed_values_from_extensions`, `a_source_of_the_wrong_shape_is_a_mismatch_on_its_port`; `ov-std` `collections::tests::*` |
| 8 | Optional values have explicit semantics | done | `optional_inputs_are_absent_unless_supplied`, `an_empty_list_and_an_absent_optional_keep_their_type`, `optionals_are_explicit_about_absence`, `access_outside_a_list_is_none_not_an_error` |
| 9 | Structures can be defined and inspected | done | defined through the SDK: `structures_fill_defaults_and_reject_unknown_or_missing_fields`, `a_malformed_structure_from_a_node_is_rejected`; generated make/fields nodes: `structs::tests::*`; shipped in the example extension (`example.tolerance`, `example.dimension_report`: `the_tolerance_structure_fills_in_its_defaults`) and used by `examples/dimensional-inspection`; inspected in tests (`editors.test.ts`, `dimensional.test.ts`) and in the running application (e2e "the published structure is shown field by field"). Not included: structure types declared inside a workflow file — a structure is defined by an extension |
| 10 | Extension-defined types require no engine-specific modifications | done | every type in `tests/types.rs` and the example extension is registered through `Registrar`; `the_core_value_shapes_are_reserved` |
| 11 | Generic nodes can resolve concrete types | done | engine: `generic_nodes_resolve_from_their_sources_and_the_plan_is_concrete`, `the_same_generic_definition_is_instantiated_at_different_types`, `an_integer_source_widens_to_float_in_either_order`; standard nodes through the session: `generic_collection_nodes_resolve_and_execute_in_a_workflow`, `a_type_argument_can_be_chosen_cleared_undone_and_redone` |
| 12 | Conflicting type constraints produce diagnostics | done | `conflicting_sources_are_reported_with_both_types`, `capability_constraints_are_enforced`, `explicit_arguments_are_validated`, `an_uninferable_parameter_needs_an_explicit_argument` |
| 13 | Invalid connections cannot enter executable plans | done | a plan exists only without errors (`reports_all_binding_errors_at_once`, the tests of 12, `a_source_of_the_wrong_shape_is_a_mismatch_on_its_port`); the executor re-checks values (`invalid-value`); the editor refuses incompatible drops (`connection_candidates_come_from_the_compiler`, e2e) |
| 14 | Generic collection nodes execute correctly | done | 20 list and optional nodes in `ov-std` (`collections::tests::*`, 9 tests), generic `equal`/`not_equal`/`select` (`logic::tests::*`); in a workflow: `generic_collection_nodes_resolve_and_execute_in_a_workflow` |
| 15 | Typed variables have explicit scope and lifetime | done | scopes `constant`, `configuration`, `execution` ([variables.md](variables.md), ADR 0015). `crates/ov-engine/tests/variables.rs`: `a_configuration_variable_uses_its_default_unless_the_run_sets_it`, `a_value_set_for_one_run_does_not_leak_into_the_next`, `an_execution_variable_is_computed_from_its_source_in_every_run`, `declarations_that_contradict_their_scope_are_rejected`, `values_and_sources_are_checked_against_the_declared_type`. Variables are single-assignment; mutable variables are out of scope |
| 16 | Variable references survive display-name changes | done | `bindings_refer_to_the_identifier_so_a_display_name_can_change` (engine), `renaming_a_variable_keeps_every_binding` (session), `variables.test.ts`, e2e (rename in the running application) |
| 17 | Variable input bindings execute correctly | done | engine `variables.rs` (25 tests: folding, conversion, ordering through variables, chains, failure propagation, cycles); session `variables_are_declared_bound_and_executed`, `an_execution_variable_carries_a_node_result_to_its_readers`; CLI `configuration_variables_are_set_from_the_command_line`, `test_cases_set_configuration_variables`; e2e |
| 18 | Expression bindings execute correctly | done | `crates/ov-engine/tests/expressions.rs` (29 tests): `an_expression_binding_computes_an_input`, `…_reads_node_outputs_and_orders_the_nodes`, `the_port_type_gives_context_dependent_literals_their_type`, `an_expression_resolves_the_type_parameter_of_a_generic_node`, `a_variable_can_be_computed_by_an_expression`, `configuration_values_reach_expressions`; language semantics in `crates/ov-expr/tests/expressions.rs` (19 tests); session `an_expression_binding_is_validated_executed_undone_and_redone`; CLI `expression_bindings_are_validated_and_executed_from_the_command_line`; e2e (an expression written in the running application is executed). Language: [expressions.md](expressions.md), ADR 0016 |
| 19 | Expressions are parsed and type-checked before execution | done | parse and check happen in `compile`; a workflow with an expression error has no plan: `a_syntax_error_is_reported_at_the_port_with_its_position`, `a_result_of_the_wrong_type_is_a_type_mismatch`, `a_variable_expression_is_checked_against_the_declared_type`, `a_constant_expression_is_evaluated_when_compiling`; session `an_invalid_expression_is_stored_and_reported_not_rejected` (the run is refused) |
| 20 | Expression dependencies are tracked | done | `dependencies_are_read_from_the_expression`, `an_expression_reads_node_outputs_and_orders_the_nodes`, `a_variable_expression_carries_its_node_dependencies_to_its_readers`, `expressions_that_read_each_other_through_nodes_are_a_cycle`, `variables_defined_by_each_other_through_expressions_are_a_cycle`, `a_failed_source_node_skips_the_reader_of_the_expression`; shown in the editor (`ExpressionCheck.variables/inputs/nodes`, `expressions.test.ts`); generated layout follows them (`generated_positions_follow_expression_dependencies`). Not drawn as edges on the canvas |
| 21 | Expressions are not unnecessarily reparsed during execution | done | `crates/ov-engine/tests/expression_parsing.rs`: a counter in the parser shows one parse per distinct expression text per compilation and none in 200 runs. The plan holds a typed tree with resolved references; names are not looked up at run time either |
| 22 | Extensions can register custom expression functions | done | `Registrar::register_function` with typed, generic and overloaded signatures (`ov-core` `function.rs`, registry validation); used by `ov-std` for 31 signatures (`functions::tests::*`) and by test extensions (`extension_functions_are_called`, `a_failing_function_fails_the_run`); listed by `ov nodes` and `Catalog.functions`; the independent example extension registers `example.limits`, `example.within` and `example.deviation` (`limits_come_from_a_tolerance_and_a_guard_band`, `an_impossible_tolerance_is_an_error_not_an_empty_interval`), called by the expressions of `examples/dimensional-inspection` |
| 23 | Invalid expressions produce meaningful diagnostics | done | codes `expression-syntax`, `expression-too-complex`, `unknown-function`, `unknown-field`, `untyped-expression`, `expression-evaluation` plus the existing `unknown-…` and `type-mismatch`, each with a text span: `unknown_names_are_reported_with_the_usual_codes`, `a_type_error_inside_an_expression_points_at_the_operand`, `several_errors_are_reported_together`, `type_errors_explain_what_was_expected`, `an_expression_reading_a_broken_variable_is_not_blamed`; CLI prints line, column and text (`expression_errors_are_printed_with_their_position`); editor shows them while typing with UTF-16 positions (`an_expression_is_checked_without_changing_the_document`, `expressions.test.ts`, e2e) |
| 24 | Complex values can be inspected dynamically in the frontend | done | `ValueView` for enums, lists, optionals, structures and opaque values with exposed parts (`editors.test.ts`, `dimensional.test.ts` on fixtures generated from the example); in the running application `e2e/dimensional-inspection.mjs` checks a published structure, an opaque extension value with its parts and an optional node output |
| 25 | Binding changes support undo and redo | done | constant, connection and workflow-input bindings: `revisions_undo_and_redo`, e2e; variable bindings and declarations: `variable_and_binding_changes_undo_and_redo`, `removing_a_variable_unbinds_it_and_undo_restores_the_bindings`, e2e; expression bindings: `an_expression_binding_is_validated_executed_undone_and_redone`, e2e (Ctrl+Z / Ctrl+Y on an applied expression) |
| 26 | Workflow format migrations are tested | done | see 1; `files_outside_the_supported_version_range_are_refused_with_a_reason`, `save_as_of_an_upgraded_file_leaves_the_original_alone`, `migrate_reports_first_and_rewrites_only_when_asked_keeping_a_backup` |
| 27 | Image ownership remains correct through composite values | done | `images_inside_composites_share_their_pixels` (core), `images_inside_lists_are_shared_not_copied` (engine), `image_values_serialize_as_metadata_only` |
| 28 | CLI and desktop produce equivalent semantic results | done | e2e compares the desktop results of the saved example with `ov run`; `variables_give_the_same_results_in_the_session_and_the_cli`; `expressions_give_the_same_results_in_the_session_and_the_cli` (same outputs and the same diagnostics); `the_dimensional_inspection_agrees_between_the_session_and_the_cli` (accepted, rejected, invalid, and after an edit saved by the session); `e2e/dimensional-inspection.mjs` compares what the application shows with `ov run` on the file it saved |
| 29 | The independent example extension proves the new SDK contracts | done | `ov-ext-example` depends on `ov-core` only and registers: an enum (`example.flip_axis`, `example.inspection_mode`), two structures with generated nodes, an opaque type with a declared capability and inspectable parts (`example.limits`: `limits_are_opaque_equatable_and_inspectable`), a node consuming it (`limit_bounds_reads_the_opaque_value`), a generic node with a constrained parameter (`distinct_is_generic_over_equatable_items`) and three expression functions. Nothing in `ov-core`, `ov-expr`, `ov-engine`, `ov-session` or the frontend names any of them |
| 30 | The new demonstration workflow has passing, rejected and invalid test cases | done | `examples/dimensional-inspection`: 6 cases (2 accepted, 2 rejected, 2 invalid — an empty measurement list and a guard band wider than the tolerance); `ov test` passes them (`the_dimensional_inspection_suite_passes`) |
| 31 | Existing regression tests remain passing | done | every Milestone-1 test still exists and passes; one assertion text changed (`expected 3 but got 12` instead of the debug form) |
| 32 | New frontend and backend tests pass | done | at the end of M2.7 on Windows: `cargo test --workspace`, `pnpm test`, both example suites, `pnpm e2e`; the counts are in the commit of each increment |
| 33 | Desktop end-to-end verification passes on the available platform | done, with one known intermittent step | `pnpm e2e` on Windows 11; 93 checks at the end of M2.6 (70 on the foreground-ratio example, 23 on the dimensional-inspection example). The connection-drag step timed out in one of six runs during M2.4 and in one of five during M2.5 ("timed out waiting for the dragged connection"); it passes when repeated. Examined in M2.7: not reproduced in 11 further consecutive runs, cause **not identified**. The step now measures the source port again after the preceding drag and, if it times out, reports the page state (edge count, connection line, element under the pointer) so that the next occurrence can be diagnosed. Treat a single failure of this step as the known flake and a repeated one as a defect |
| 34 | Relevant benchmark results are documented | done | [benchmark-results.md](benchmark-results.md): Milestone-1 baseline and measurements after the changes for both examples (run path unchanged, compilation about 60 % slower on the unchanged workflow). Not measured: large graphs, long lists, the desktop edit round trip, memory |
| 35 | Documentation reflects the actual implementation | done | updated with each increment; `every_standard_node_is_documented` and `every_standard_function_is_documented` compare the standard-library page with the registry; limitations are listed in [desktop.md](desktop.md), [expressions.md](expressions.md), [type-system.md](type-system.md) and ADR 0017 |

Additional criteria adopted for this milestone:

| # | Criterion | Status | Evidence |
| --- | --- | --- | --- |
| 36 | An older file is never overwritten without a backup | done | session and CLI migration tests; e2e compares the `.v1.bak` with the original |
| 37 | Unregistered node and data types are preserved and reported, not dropped | done | `a_missing_extension_type_is_reported_and_the_document_is_kept` |
| 38 | A node output that does not match its resolved type cannot propagate | done | `a_node_that_produces_an_undeclared_variant_fails_…`, `a_malformed_structure_from_a_node_is_rejected` |
| 39 | Arithmetic and expression failures (division by zero, overflow, non-finite results) are defined and tested | done | defined in [expressions.md](expressions.md#evaluation-failures). Language: `arithmetic_failures_are_errors_not_wrong_values`, `integer_literals_cover_the_whole_range`, `failing_functions_fail_the_evaluation`, `logic_is_lazy`, `lists_and_optionals` (index out of range), `deep_and_long_expressions_are_rejected_not_overflowed`. Engine: `a_failing_evaluation_fails_the_node_and_invalidates_the_result`, `integer_overflow_and_non_finite_results_fail_the_run`, `a_failing_variable_expression_fails_only_its_readers`, `a_branch_that_is_not_taken_does_not_fail`. Standard functions: `functions::tests::numbers` (overflow, negative root, out-of-range rounding). Node arithmetic was already covered in Milestone 1 (`std.math.divide` by zero fails the node) |
| 40 | Panic containment is reviewed and its limits documented | done | [ADR 0017](adr/0017-panic-containment.md): panics in `Node::execute` and in expression functions become failed nodes (`a_panicking_node_fails_its_run_and_is_replaced`, `a_panicking_function_fails_the_run`); the ADR lists what is not contained (aborts, endless loops, `register`, factories, `reset`, `CustomValue` methods) |
| 41 | Type compatibility is shown while a connection is dragged, judged by the backend | done | `connection_candidates_come_from_the_compiler`, `connection.test.ts`, e2e (candidate outlined, other type dimmed, drop refused) |

Explicitly outside this milestone: control-flow graphs, loops, recursive
subgraphs, state machines, streaming, GPU, cameras, PLC communication,
dynamic plugin loading, WebAssembly, Python, fixtures and calibration,
metrology, AI inference, HMI, runtime export. Tuples, maps and result types
are deferred. Variables are immutable within an execution: assignment
needs ordered side effects, which belong to the control-flow milestone.

## AI-native track

Beside the numbered milestones; architecture and the limitations found in
the review of Milestone 2 are in
[ai-native-architecture.md](ai-native-architecture.md) (ADR 0018). When each
step starts is not decided; the order is.

| Step | Content | Status |
| --- | --- | --- |
| A0 | Commands, revisions, atomic batches (`Session::transact`), catalog with functions and the expression language, structured diagnostics, description guard, architecture document | done with Milestone 2: `a_batch_of_commands_is_one_revision_and_one_undo_step`, `a_batch_with_a_rejected_command_changes_nothing`, `an_edit_based_on_an_outdated_revision_is_refused`, `the_catalog_describes_the_expression_language`, `everything_in_the_catalog_is_described`, `language::tests::*` |
| A1 — agent-ready services | Element queries, summary, dependency and subgraph extraction; data fields on diagnostics; examples, constraints and port documentation in metadata; JSON Schemas; execution trace and durable image references; test-suite commands; completion as a backend query; driving a session from outside a Rust process | open |
| A2 — MCP server and safety | Thin MCP adapter over the session and engine; permission classes, approval, isolated workspaces, previews, budgets, audit trail; compact graph form; the desktop sends revisions with its edits | open |
| A3 — embedded assistant | Provider-neutral model interface with providers as extensions; proposal workflow in the desktop; agent tool, context and knowledge contributions from extensions | open |
| A4 — agent evaluation | Task format, harness scored by the engine, scripted baseline agent, reference tasks | open; dataset measures need Milestone 4 |

Not planned until something concrete needs it: a textual workflow DSL,
one tool per node type, agents with access to hardware or deployment.

## Later: space and geometry

Geometry types; coordinate frames and transforms; fixtures; units;
interactive ROIs; overlays in the viewer. (Previously listed under
Milestone 2.)

## Milestone 3 — programming model

Subgraphs as reusable nodes; conditionals and bounded loops as explicit
constructs; mutable variables with ordered writes; breakpoints and
intermediate value inspection; first optimisation passes gated by
capabilities.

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
