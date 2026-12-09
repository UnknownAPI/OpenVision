# Roadmap

Last updated: 2026-12-09.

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
| A1 — agent-ready services | Element queries, dependency extraction; data fields on diagnostics; examples, constraints and port documentation in metadata; JSON Schemas; durable image references; test-suite commands; completion as a backend query; driving a session from outside a Rust process. Delivered with Milestone 3: workflow summary (`ov inspect`), extraction of a subgraph (`extract_subgraph`), execution trace (`ov run --trace / --events`) | partial |
| A2 — MCP server and safety | Thin MCP adapter over the session and engine; permission classes, approval, isolated workspaces, audit trail; a compact form that is read back. Delivered with Milestone 3: patches with dry runs, run budgets, the read-only compact projection, the desktop sends revisions with its edits. Delivered with Milestone 4.5: `ov-mcp` over stdio ([mcp.md](mcp.md)), permission profiles and roots ([agent-permissions.md](agent-permissions.md)). Open: approval, audit trail, live shared sessions, HTTP transport | partial |
| A3 — embedded assistant | Provider-neutral model interface with providers as extensions; proposal workflow in the desktop; agent tool, context and knowledge contributions from extensions. Delivered with Milestone 4.5: pure agent tools from extensions ([agent-tools.md](agent-tools.md)) | open (agent tools done) |
| A4 — agent evaluation | Task format, harness scored by the engine, scripted baseline agent, reference tasks | partial: task format, harness, scripted and idle agents and three tasks with Milestone 4.5 ([agent-evaluation.md](agent-evaluation.md)); model-driven agents, adversarial and dataset tasks open |

Not planned until something concrete needs it: a textual workflow DSL,
one tool per node type, agents with access to hardware or deployment.

## Milestone 3 — visual programming, composition and control flow

Complete; criterion 8 was completed in M4.0. Increments:
M3.0 baseline and execution architecture · M3.1 subgraphs and nested
execution · M3.2 lazy conditionals and match · M3.3 bounded loops and
collection operations · M3.4 state, effects, errors and budgets ·
M3.5 transactions, patches and extract-subgraph · M3.6 machine-readable CLI
and compact projection · M3.7 traces, desktop debugging and the
multi-component demonstration · M3.8 verification.

Nothing below is claimed beyond the named evidence. Verified on Windows
only; nothing has been pushed, so CI has not run.

**Deferred, with the reason:**

- Criterion 8 was partial at the end of the milestone and was completed
  as the first increment of Milestone 4 (M4.0): see its row.
- From the desktop-debugging list of the specification (not acceptance
  criteria): values of local variables as such, image previews inside
  subgraphs, breakpoints and stepping, and progress beyond counts are not
  implemented ([tracing.md](tracing.md#not-implemented)).
- Not interrupting a node that does not poll for cancellation is a stated
  limit of in-process extensions, not a defect to fix here.

Baseline before M3 (commit `e519bea`): all commands of `CLAUDE.md` passed,
including both example suites and both desktop end-to-end scenarios. The
architecture is [ADR 0019](adr/0019-structured-execution-model.md);
subgraphs are documented in [subgraphs.md](subgraphs.md), `if` and `match`
in [control-flow.md](control-flow.md).

Status values as for Milestone 2: **done**, **partial**, **open**.

| # | Criterion | Status | Evidence / what is missing |
| --- | --- | --- | --- |
| 1 | Existing M1 and M2 workflows remain compatible | done | `files_of_both_earlier_format_versions_are_migrated` (engine; the frozen files in `tests/data/milestone-1` and `milestone-2` load, migrate to v3 and run); CLI `a_milestone_1_workflow_runs_unchanged_and_gives_the_same_results`, `migrate_reports_first_and_rewrites_only_when_asked_keeping_a_backup`; session `an_older_file_is_upgraded_in_memory_and_backed_up_on_the_first_save`. Re-verified at the end of the milestone (M3.8) |
| 2 | Reusable typed subgraphs can be defined | done | `a_call_maps_typed_inputs_and_outputs_and_uses_interface_defaults`, `the_ports_of_a_call_are_the_interface_of_its_subgraph`, `arguments_are_checked_against_the_interface`, `subgraphs_and_operations_round_trip_through_the_file_format`; session `a_subgraph_is_built_called_and_run_with_commands_alone` |
| 3 | Subgraphs can be instantiated multiple times | done | `every_place_a_subgraph_is_used_has_its_own_node_state`; CLI `a_workflow_with_subgraphs_runs_and_reports_what_happened_inside_each_call` |
| 4 | Nested subgraphs execute correctly | done | `subgraphs_nest_and_a_failure_names_the_path_to_its_origin`, `a_subgraph_runs_on_its_own_as_a_workflow` |
| 5 | Subgraph-local scope is isolated | done | `a_subgraph_sees_nothing_of_the_graph_that_runs_it`, `a_subgraph_has_constants_and_execution_variables_but_no_configuration`; session `candidates_and_expressions_are_checked_inside_a_subgraph` |
| 6 | Invalid recursion is detected | done | `recursion_is_rejected_whether_direct_or_indirect`; at run time `the_call_depth_is_limited` |
| 7 | Subgraphs appear dynamically in the node library | done | `subgraphs.test.ts` "lists the subgraphs in the library, adds calls and creates new ones"; e2e `subgraphs.mjs` "the library lists the new subgraph" |
| 8 | Users can navigate and edit nested graphs | done (M4.0) | open from a node, the inspector or the library; breadcrumbs; every panel and every edit follows the shown graph (`subgraphs.test.ts`; e2e `subgraphs.mjs`). Branching nodes list their subgraphs and open them (e2e `branches.mjs`). Run results of a chosen subgraph run on the canvas (`trace.test.ts`, e2e `components.mjs`). Completed in M4.0: the inspector changes the subgraph of every role, adds and removes optional roles (`else`, `fallback`, `default`) and cases of a `match` by value, and edits `after` — all through `set_body` / `set_order`, as described by the backend (`body_choices`): session `branches_and_cases_of_an_existing_node_are_changed_with_set_body`, `cases_of_a_match_are_added_changed_and_removed_by_value`; `bodies.test.ts`; e2e `branches.mjs` (case added and undone, default changed and undone, order saved) |
| 9 | Compatible node groups can be extracted into reusable subgraphs | done | `extract_subgraph`: `nodes_are_extracted_into_a_subgraph_and_everything_is_reconnected` (inputs and outputs derived, bindings, expressions, orderings and published outputs reconnected, ids and arrangement kept, same results, one undo step, also inside a subgraph), `an_extraction_that_would_not_be_equivalent_changes_nothing`; desktop: `e2e/subgraphs.mjs`. Inlining is not implemented (deferred, [transactions.md](transactions.md#not-implemented)) |
| 10 | Conditional branches execute lazily | done | `only_the_chosen_branch_runs`, `an_if_without_else_runs_nothing_when_the_condition_is_false`; session `an_if_is_added_with_its_subgraphs_filled_and_run`, `select_computes_both_values_where_if_runs_one_subgraph` (the eager `std.logic.select` fails where `if` completes); CLI `branches_run_lazily_from_the_command_line_and_say_which_one_ran`; e2e `branches.mjs` |
| 11 | Inactive branches cannot perform side effects | done | `the_branch_that_is_not_chosen_can_neither_fail_nor_count` (a panicking node and a counter in the branch not taken: no failure, no count), `only_the_chosen_branch_runs` (the probe of the other branch never logs); capabilities of the node are those of all branches (`a_branch_may_read_the_condition_and_capabilities_are_those_of_all_branches`) |
| 12 | Branch output types are validated | done | `branches_must_agree_on_inputs_and_outputs` (`branch-input-mismatch`, `branch-output-mismatch`, `if` without `else` and outputs), `the_ports_of_an_if_are_the_condition_and_what_the_branches_declare` |
| 13 | Switch or match operations execute correctly | done | `a_match_on_an_enum_runs_the_case_of_the_variant`, `a_match_must_cover_its_type_or_have_a_default`, `cases_are_checked_against_the_matched_type` (`match-not-exhaustive`, `duplicate-case`, `unknown-case`), `integers_and_strings_are_matched_and_a_case_receives_the_value`; session `a_match_is_added_then_changed_by_replacing_the_node`. Matched types: boolean, integer, string, enumeration. Not included: optionals, floats, ranges or patterns |
| 14 | Bounded loops execute correctly | done | `repeat_runs_a_given_number_of_times`, `repeat_until_stops_or_fails_at_its_limit`, `loops_nest_and_node_state_in_a_body_lasts_across_iterations`, `a_loop_must_use_the_interface_of_its_body_consistently` (`invalid-loop`), `a_loop_cannot_run_the_subgraph_it_is_in`; session `a_repeat_is_added_and_runs_its_body_a_number_of_times`. Sequential only; no `while` over outer state (there is no mutable state yet, M3.4) |
| 15 | Collection iteration works with reusable functions | done | `for_each` runs a subgraph per item: `for_each_maps_reduces_and_passes_the_index`, `an_empty_list_runs_nothing_and_gives_empty_lists_and_initial_values`, `a_failing_iteration_fails_the_loop_and_names_itself`; session `a_for_each_is_added_filled_extended_and_run`; example `examples/width-tolerances` (3 cases); e2e `loops.mjs` (18 checks) |
| 16 | Map, filter and reduce are available | done | as uses of `for_each`: collected outputs (map), `keep` (filter: `keep_filters_the_items`), `carry` (reduce). All three in one loop in `examples/width-tolerances`. They are not separate operations |
| 17 | Iteration limits are enforced | done | `max_iterations` is required by the format (`loops_round_trip_and_a_loop_without_a_bound_is_not_a_workflow`); `every_loop_is_bounded_by_its_own_limit_and_by_the_run` (own bound, `max_loop_iterations`, `max_collection_size`, `max_operations`); CLI `loops_run_from_the_command_line_within_their_bounds` |
| 18 | Mutable variables have explicit ordering and scope | done | scope `state` and `set` nodes: `state_is_read_and_written_in_the_order_the_graph_fixes`, `state_belongs_to_one_execution_of_its_graph` (scope isolation, every iteration and every run starts from the initial value), `a_failed_write_leaves_the_variable_and_fails_its_readers`, `state_declarations_and_writes_are_validated`; session `a_state_variable_is_declared_written_and_ordered_with_commands`. State lives for one execution of its graph; nothing persists across runs except in stateful nodes |
| 19 | Ambiguous state access is rejected or explicitly resolved | done | `an_access_that_is_not_ordered_against_a_write_is_rejected` (`ambiguous-state-access` for conflicting writes and for a read not ordered against a write; resolved by `after` or a connection), `a_state_without_an_initial_value_must_be_written_before_it_is_read` (`state-read-before-write`); CLI: `ov validate` exits 2. Limitation: accesses of a node with another error are checked once that error is fixed |
| 20 | Side effects preserve defined execution order | done | effects run in plan order, the same in every run; `after` states an order (`after_orders_nodes_that_exchange_no_data`); an order that is not stated is the warning `unordered-effects` (`effects_without_a_stated_order_are_reported_and_run_in_a_fixed_order`; session `effects_whose_order_is_not_stated_are_a_warning_in_the_document`). A warning, not an error: see [state-and-effects.md](state-and-effects.md#effects). Example node with an effect on an in-memory resource: `example.journal.append` |
| 21 | Errors contain meaningful nested execution context | done | `NodeError::path` through calls, branches, iterations and attempts: `subgraphs_nest_and_a_failure_names_the_path_to_its_origin`, `loops_nest_and_node_state_in_a_body_lasts_across_iterations` (`row[1]/cells/step[1]/check`), `a_retry_is_bounded_and_every_attempt_is_reported` (`risky[2]/ready`); the fallback of a `try` receives path and message. Structured handling: `a_failure_the_workflow_may_handle_runs_the_fallback`, `without_a_fallback_the_last_failure_fails_the_node`, `cancellation_budgets_and_internal_errors_are_never_caught`; `std.control.assert` / `require` / `fail` |
| 22 | Cancellation propagates through supported execution operations | done | calls: `cancellation_inside_a_subgraph_cancels_the_run`; branches: `branches_nest_and_cancellation_and_budgets_reach_into_them`; loops: `cancellation_ends_a_loop_between_iterations`; `try`: `cancellation_budgets_and_internal_errors_are_never_caught`; cleanup after cancellation: `what_a_node_holds_is_released_however_the_run_ends`. A node that is executing is not interrupted: it has to poll |
| 23 | Execution budgets prevent uncontrolled loops | done | call depth, operation count, duration: `the_operation_budget_counts_nodes_in_subgraphs`, `the_call_depth_is_limited`, `a_duration_budget_of_zero_stops_before_the_first_node`. Loop iterations and collection size: `every_loop_is_bounded_by_its_own_limit_and_by_the_run`, `repeat_until_stops_or_fails_at_its_limit` |
| 24 | Execution traces distinguish nested calls and iterations | done | `NodeReport::nested` per call, branch and iteration; `trace_events` gives every execution an id, a parent and a unique path (`trace_events_give_every_execution_an_identity_and_a_parent`); inclusive and exclusive time (`exclusive_time_counts_nothing_twice`); levels minimal / normal / debug (`trace_levels_decide_how_much_a_report_describes`); bounded per loop and over the run, failures always kept (`a_report_keeps_a_bounded_number_of_iterations`, `a_trace_is_bounded_over_the_whole_run`); `ov run --trace / --events`. [tracing.md](tracing.md). Not done: values of local variables as such, a profiling level, events while the run executes |
| 25 | Resource ownership remains correct | done | node state: one instance per call site, reset recursively (`every_place_a_subgraph_is_used_has_its_own_node_state`); a panicking nested node is replaced (`a_panic_inside_a_subgraph_fails_the_call_and_nothing_else`). Resources of nodes with effects: provided by the host, released in `Node::end_run` however the run ends — `what_a_node_holds_is_released_however_the_run_ends`, `nodes_inside_subgraphs_are_released_once_per_run`, `a_failing_or_panicking_cleanup_is_reported_and_does_not_stop_the_others`, `a_run_without_the_resource_fails_in_a_way_a_workflow_may_handle` (`crates/ov-engine/tests/resources.rs`) |
| 26 | Semantic editing operations are programmatically accessible | done | every operation is an `EditCommand` with a JSON form and stable error codes (`EditError::code`): nodes, connections, bindings, order, variables (`rename_variable`: `a_variable_is_renamed_everywhere_it_is_named`), subgraphs and their interfaces (`within`), `replace_node`, `add_operation`, `extract_subgraph`, inputs and outputs, resources (`Session::set_resources`). Tests: `crates/ov-session/tests/{session,subgraphs,branches,loops,effects,transactions}.rs` |
| 27 | Multi-operation graph transactions are atomic | done | `Session::transact` (`a_batch_of_commands_is_one_revision_and_one_undo_step`); patches with transaction-local references and two validation policies: `a_patch_creates_and_connects_nodes_without_knowing_their_ids`, `a_draft_is_accepted_structurally_and_refused_where_it_has_to_run`, `a_patch_refers_to_the_subgraphs_an_operation_creates_and_reports_what_it_affects` |
| 28 | Failed transactions leave the graph unchanged | done | `a_batch_with_a_rejected_command_changes_nothing`, `a_patch_that_fails_leaves_the_document_unchanged` (workflow, revision, document state and history compared), `an_extraction_that_would_not_be_equivalent_changes_nothing` |
| 29 | Stale document revisions are detected | done | `an_edit_based_on_an_outdated_revision_is_refused`; patches: `stale-revision` in `a_patch_creates_and_connects_nodes_without_knowing_their_ids`; desktop: every edit carries the revision shown (`sends the revision it shows with every edit and catches up when it is stale`) |
| 30 | Transaction dry runs do not modify the workflow | done | `Session::check_patch(&self)`: same outcome as applying, document state compared before and after (`a_patch_creates_and_connects_nodes_without_knowing_their_ids`), same errors (`a_patch_that_fails_leaves_the_document_unchanged`). Nothing is executed |
| 31 | Transactions integrate with undo and redo | done | one undo step per transaction, patch and extraction; redo restores the identical workflow: `a_patch_creates_and_connects_nodes_without_knowing_their_ids`, `nodes_are_extracted_into_a_subgraph_and_everything_is_reconnected` |
| 32 | Structured graph patches can be applied through a programmatic interface | done | `Patch` (`openvision.patch` v1), `Session::apply_patch` / `check_patch`, `PatchOutcome` with resolved ids, change summary and diagnostics, `PatchError` with stable codes: `crates/ov-session/tests/transactions.rs`, [transactions.md](transactions.md). From the command line: `ov patch [--dry-run] [--expect-hash] [--output]` with a check between reading and writing and a replacing write — `a_patch_is_applied_to_a_workflow_file_or_refused_without_writing`. No coordination with a document open in the desktop (documented) |
| 33 | Machine-readable CLI discovery and diagnostics are available | done | `ov nodes / types / functions / inspect / validate / patch / run / test / bench --json`: one JSON document on stdout with `schema` and `schema_version`, also on failure (`openvision.error` with a code); exit codes 0 / 1 / 2; people are addressed on stderr. `a_workflow_and_the_catalog_are_described_for_programs`, `a_patch_is_applied_to_a_workflow_file_or_refused_without_writing`; [machine-interface.md](machine-interface.md). Not done: JSON Schema documents; finer error codes than `command-failed` for some failures |
| 34 | Compact workflow representations can be generated | done | `ov_engine::compact`, `ov inspect --compact`: read-only, omissions documented, 21–33 % of the file and 34–49 % of the minified file on the four examples (measured, [machine-interface.md](machine-interface.md#the-compact-projection)). `the_compact_projection_says_what_is_computed_in_one_line_per_thing`; structured description with resolved types: `a_workflow_is_described_with_what_the_compiler_resolved` |
| 35 | Canonical workflow serialization remains deterministic | done | `subgraphs_and_operations_round_trip_through_the_file_format`; `every_example_has_one_canonical_form_and_one_content_hash` (all five examples: canonical form reads back equal, writes back identical, one hash); `the_committed_example_opens_clean_and_resaves_byte_identically`; `the_content_hash_follows_the_meaning_of_the_file_not_its_formatting` |
| 36 | Previous schema versions migrate correctly | done | workflow v1, v2 → v3: `files_of_both_earlier_format_versions_are_migrated`, CLI `migrate_reports_first_and_rewrites_only_when_asked_keeping_a_backup`; layout v1 → v2 is read unchanged. The file format did not change after M3.4 (still version 3) |
| 37 | The independent extension demonstrates the new execution contracts | done | `examples/extensions/ov-ext-example` (depends on `ov-core` only): `example.journal.append`, a node with an effect on a host-provided in-memory resource that opens a session per run and closes it in `end_run` (`src/journal.rs`, 2 unit tests); used through the session (`crates/ov-session/tests/effects.rs`), the CLI (`state_handled_failures_and_effects_run_from_the_command_line`) and the desktop (`e2e/effects.mjs`) |
| 38 | The multi-component example executes successfully | done | `examples/component-inspection`: a typed list of detections (supplied as data), an enum mode (`match`), the expected count, a reusable subgraph per component (`for_each` → `call`), a local variable, tolerances, collected lists, statistics with a handled failure (`try`), a structured part result. CLI: `the_component_inspection_suite_passes`; desktop: e2e `components.mjs` (open, run, inspect the nested trace, edit, validate, save, compare with the CLI); patched and rerun without a GUI: `the_component_inspection_is_patched_validated_and_rerun_without_a_gui` |
| 39 | Passing, rejected and invalid inspection cases are tested | done | `component_inspection.ovtest.json`, 10 cases: all valid, one defective, the other mode, missing components, an invalid measurement (run failed, outputs invalid), empty detections, a recoverable failure, a loop budget, the loop bound of the file, a guard band; cancelled: `a_cancelled_component_inspection_is_invalid_and_says_so`. Test cases can set a budget and name the error kind they expect (`a_test_case_states_the_kind_of_error_it_expects`) |
| 40 | CLI and desktop results are semantically equivalent | done | every e2e scenario compares what the application shows with `ov run` on the file it saved: `subgraphs.mjs`, `branches.mjs`, `loops.mjs`, `effects.mjs`, `components.mjs` (also the trace paths) |
| 41 | New frontend features use actual backend services | done | nodes of every kind are drawn from `DocumentState::definitions`, operations offered from `Catalog::operations`, bodies from `DocumentState::bodies`, nested results by following `NodeReport::nested`; all frontend fixtures are generated by the backend (`frontend_fixtures.rs`); no frontend code names an operation or a node type (checked by search at M3.8) |
| 42 | All existing and new automated tests pass | done | at the M3.8 commit: `cargo test --workspace`, `pnpm test` (162), four example suites, `cargo clippy --workspace --all-targets -- -D warnings` |
| 43 | Desktop end-to-end verification passes on available platforms | done | Windows: `pnpm e2e`, seven scenarios, at the M3.8 commit. Linux and macOS: not run |
| 44 | Relevant performance measurements are documented | done | [benchmark-results.md](benchmark-results.md#after-milestone-3-subgraphs-control-flow-state-traces-patches): flat workflows against the Milestone 2 figures; call, branch and iteration cost; 100 000 iterations; state variables; trace levels; validation; compact projection and inspection; patch dry run and application. Measured with `crates/ov-cli/examples/m3_bench.rs`. Not measured: memory, images in loops, other machines |
| 45 | AI-native architecture requirements remain satisfied | done | every operation added in M3 is an `EditCommand` or a session/engine function with a headless test; patches, dry runs, inspection and the compact projection are reachable without a GUI (`the_component_inspection_is_patched_validated_and_rerun_without_a_gui`); diagnostics, edit errors, patch errors and CLI failures have stable codes; `everything_in_the_catalog_is_described`; no model provider anywhere |
| 46 | Documentation accurately reflects implementation and limitations | done | [subgraphs.md](subgraphs.md), [control-flow.md](control-flow.md), [state-and-effects.md](state-and-effects.md), [transactions.md](transactions.md), [machine-interface.md](machine-interface.md), [tracing.md](tracing.md), each with a list of what is not implemented; ADR 0019 and 0020; this table |

## Milestone 4 — spatial vision foundations

Implemented and merged into `main` (PR #2, `4bdf5d3`, 2026-12-09).
Acceptance in the running desktop is open (rows 29–32, 34–36, 48, 53 are
`partial`); closing it is part of the
[M4.5 specification](specifications/m4.5-agent-access.md#part-1--m4-closure). Geometry, physical quantities, coordinate frames, fixtures,
regions of interest, transformations and overlays as platform concepts.
Increments: M4.0 M3 closure and baseline · M4.1 quantities and geometry ·
M4.2 frames and transformations · M4.3 fixtures and image spatial
metadata · M4.4 regions of interest · M4.5-internal (named **M4.V** here,
to keep it apart from the agent-access milestone 4.5) overlays and the
spatial desktop · M4.6 measurements and the extension proof · M4.7 the
fixtured-inspection demonstration · M4.8 hardening and acceptance.

Rows 1–3 were verified on Windows; rows 4 onwards (M4.1 and later) on
Linux, by headless tests, example suites and frontend unit tests only (the
desktop e2e suite needs Windows and was not run for them). Status values: **done**,
**partial**, **open**.

| # | Criterion | Status | Evidence / what is missing |
| --- | --- | --- | --- |
| 1 | The remaining M3 editor criterion is completed | done | M3 row 8 above |
| 2 | External workflow changes cannot be silently overwritten by ordinary desktop saves | done | a save checks the hash of the file's bytes recorded at open/save/reload and refuses with `externally_modified`; overwrite is explicit; reload is one undoable change ([transactions.md](transactions.md#files-changed-by-other-programs)): session `a_file_changed_by_another_program_is_not_overwritten_by_an_ordinary_save`, `a_deleted_file_is_saved_again_and_save_as_is_not_a_conflict`; CLI `a_patch_applied_by_ov_is_not_silently_overwritten_by_a_session_save` (real `ov patch`); `disk.test.ts`; e2e `cancel-and-conflict.mjs`. Not a lock: a write between check and rename is lost (documented) |
| 3 | Desktop cancellation is verified | done | e2e `cancel-and-conflict.mjs`: a 50-million-iteration loop is cancelled from the toolbar after its counts grow, ends as `cancelled` with an invalid output, and the next run completes |
| 4 | Previous workflows remain compatible | done | workflow format unchanged (v3); quantities and geometry are new types, nothing existing changed meaning. All earlier engine/session/CLI tests and the four example suites pass unchanged. The one tightened rule: `example.tolerance` now rejects negative or non-finite deviations at construction (`an_impossible_tolerance_is_an_error_not_an_empty_interval`) |
| 5 | Physical quantities support explicit units | done | quantity kind with dimension and units ([type-system.md](type-system.md#quantities-and-units), [ADR 0021](adr/0021-quantities-and-geometry.md)); literals need a unit (`{"value": 2.5, "unit": "mm"}`) and keep it: ov-core `constants_need_an_explicit_unit_which_is_kept`; engine `a_quantity_constant_keeps_its_unit_through_a_run`, `a_bare_number_is_not_a_quantity`; desktop editor (number + unit selector) and display in `editors.test.ts`, `format.test.ts` |
| 6 | Compatible units convert correctly | done | comparison in the base unit, generated `convert`/`to_number` nodes: ov-core `values_compare_across_units_and_convert`; std `common_conversions_are_correct` (in/mm, deg/rad, min/s, cm²/mm²); example `a_limit_is_compared_across_units` (kN vs lbf). Conversions are floating point; compare with a tolerance (documented) |
| 7 | Incompatible dimensions produce diagnostics | done | `dimension-mismatch` on connections, generic inference and expressions: engine `connecting_a_quantity_of_another_dimension_is_a_dimension_mismatch`, `a_generic_quantity_node_rejects_mixed_dimensions`, `expressions_compute_with_quantities_and_keep_dimensions_apart`; ov-core `dimensions_of_quantity_types_are_compared` |
| 8 | Geometry types participate in the existing type system | done | geometry types are ordinary struct types of ov-std (`std.point2d` … `std.polygon`) with generated `make`/`fields` nodes, constants, lists and the generic editor; angles are `std.angle` quantities: engine `quantities_and_invariant_types_work_inside_lists`; std geometry tests. Coordinates are floats in the units of the (future) frame; frame identity is row 11 |
| 9 | Geometry constructors enforce documented invariants | done | type invariants (`register_invariant`) listed in the catalog and checked for constants, `make` nodes and node outputs ([type-system.md](type-system.md#invariants)): std `constructors_enforce_the_documented_invariants`; ov-core `invariants_are_documented_and_checked_wherever_a_value_is_made`, `a_panicking_invariant_is_a_violation_not_a_crash`, `invariants_belong_to_the_extension_that_registers_the_type`; engine `invariants_reject_constants_and_fail_constructors_as_input_errors` |
| 10 | Foundational geometry operations execute correctly | done | `std.geometry.*` (distance, midpoint, translate, rotate, line/segment/circle/polygon properties, projection, intersection, angle between lines, circle through three points, line and circle fits) and `std.quantity.*`: std `points_distances_and_transformations`, `segments_and_lines`, `circles_polygons_and_rectangles`, `lines_and_circles_are_fitted_to_points`, `arithmetic_keeps_the_type_and_the_unit_of_the_first_operand` |
| 11 | Geometry has explicit coordinate-frame identity where required | done | every `std.point2d` and `std.vector2d` names its frame (default `image`); composite shapes have the invariant "all its points are in one frame"; operations on several shapes fail with code `frame-mismatch` ([ADR 0022](adr/0022-frames-and-transforms.md)): std `geometry_names_its_frame_and_operations_keep_frames_apart` |
| 12 | Frame relationships are validated | done | `std.frame_tree` invariant rejects a frame with two parents and cycles (constants are rejected at compile time): std `frame_trees_are_validated_and_resolve_nested_frames` |
| 13 | Nested frames resolve correctly | done | `std.frames.resolve` composes through the nearest common ancestor, up, down and across branches: std `frame_trees_are_validated_and_resolve_nested_frames` |
| 14 | Transform direction is unambiguous | done | `std.transform2d` names `from` and `to` and maps `p_to = scale·R(angle)·p_from + (x, y)`; applying it to a shape not in `from` fails with `frame-mismatch`: std `a_transform_maps_from_its_from_frame_into_its_to_frame` |
| 15 | Valid transformations compose correctly | done | `std.transform.compose` equals stepwise application for several points; chaining in the wrong order fails: std `transforms_compose_in_order_and_invert` |
| 16 | Valid transformations invert correctly | done | `std.transform.invert` reverses direction and maps points back; a round trip is exactly the identity: std `transforms_compose_in_order_and_invert` |
| 17 | Invalid transformations produce structured errors | done | invariants reject zero/negative scale, non-identity self-transforms and invalid names; nodes fail with stable codes (`degenerate-transform`, `frame-unknown`, `frame-unreachable`, `inconsistent-frames`); `NodeError.code` survives subgraph calls and is checkable by test suites: std `invalid_transforms_are_rejected_with_reasons`; engine `a_node_error_code_survives_a_subgraph_call_and_can_be_expected_by_a_test` |
| 18 | Static fixtures work | done | a constant `std.fixture` (no source) fits every image of its frame and is refused for another frame (`frame-mismatch`); invariant requires its own frame ([ADR 0023](adr/0023-fixtures-and-image-metadata.md)): std `a_static_fixture_fits_every_image_of_its_frame` |
| 19 | Dynamic fixtures work | done | `std.fixture.locate` finds centroid and principal axis (direction from the third moment) on synthetic parts; a point fixed to the part follows a 35 px / 30° move within 0.5 px, and a half turn is told apart: std `a_dynamic_fixture_follows_the_part` |
| 20 | Nested fixtures work | done | `std.fixture.nest` composes a child pose with a dynamic parent, keeps the parent's source, refuses a pose into another frame: std `a_nested_fixture_is_placed_relative_to_its_parent` |
| 21 | Invalid fixtures cannot silently reuse stale poses | done | fixtures record the source (pixel hash) of their image; `pose_for` on another acquisition fails with `stale-fixture`, derived images of the same acquisition pass; no part fails with `localization-failed` instead of keeping a pose: std `a_fixture_cannot_be_reused_on_another_acquisition_or_without_a_part`. Repeated runs of one workflow are covered by the M4.7 example (row 47) |
| 22 | Spatial metadata propagates through supported image operations | done | frame, origin and source in `ov-core` `Image`; load sets the frame, grayscale/threshold keep it, crop moves the origin so a fixture found in a crop equals the one in the full image; metadata changes share pixels: std `spatial_metadata_propagates_through_image_operations`; core `spatial_metadata_changes_without_copying_pixels`, `the_source_identifies_the_acquisition_and_survives_derivation`; image frame shown in the desktop viewer and inspector (`format.test.ts`) |
| 23 | ROI types can be registered and inspected | done | `std.region` (frame + even-odd contours, invariant) with implicit conversions from the standard shapes; an extension registers its own ROI shape with a conversion (`example.annulus`, which `requires` `openvision.std`); `std.roi.properties` reports area, bounds and contours ([ADR 0024](adr/0024-regions-and-extension-dependencies.md)): std `regions_are_registered_and_shapes_convert_to_them`; example `an_annulus_becomes_a_region_with_a_hole`, `the_extension_requires_the_standard_library`; CLI `an_extension_shape_is_a_region_for_the_standard_nodes`. Desktop display is the generic structure view; drawing them is M4.V |
| 24 | ROIs can bind to variables and upstream values | done | a rectangle variable (set per run with `--set`, invariant checked before the run) and a fitted circle from an upstream node both feed a region port: CLI `a_region_binds_to_a_variable_and_to_an_upstream_value`, `an_extension_shape_is_a_region_for_the_standard_nodes` |
| 25 | Fixture-relative ROIs follow component translation | done | a region in the part frame, placed by a fixture found in each image, covers the same block of a translated part (95–105 px of a 100 px block, ≥ 95 % foreground): std `a_fixture_relative_region_follows_the_part`; a fixture of another acquisition is refused (`a_region_maps_with_a_transform_and_a_fixture_is_checked`) |
| 26 | Fixture-relative ROIs follow component rotation | done | same test at 30°, −63° and 180°, and translated plus rotated: std `a_fixture_relative_region_follows_the_part` |
| 27 | ROI visibility and clipping behavior are explicit | done | enum input `clipping` (`clip` reports the visible fraction, `require_inside` fails with `roi-outside-image`); a region off the image or without pixels fails (`roi-outside-image`, `roi-empty`), never an empty result; a region in another frame without a fixture is `frame-mismatch`: std `clipping_is_explicit` |
| 28 | ROI rasterization produces correct masks | done | pixel-centre rule with half-open bounds: exact pixel set of a rectangle, two rectangles sharing an edge partition the image, circle and annulus (hole) pixel counts within 1 %, crops use the image origin, masks keep the image's source: std `masks_cover_the_pixels_whose_centres_are_inside`, `clipping_is_explicit` |
| 29 | Interactive rectangle editing works | partial | `std.rectangle` overlay with `center`/`corner` handles; `Session::move_handle` + one `set_binding`: std `rectangles_circles_and_polygons_are_edited_with_handles`; session `rectangles_are_edited_by_handles_with_undo_and_redo`, `a_region_variable_is_edited_by_handles_with_undo` (a variable's value, one `set_variable`); desktop drag in the viewer sends one edit, for a constant input (inspector) and a variable (Variables panel): `spatial.test.ts` (Linux: vitest against backend-generated fixtures; not run in the built app or e2e (Windows)). Open: verification in the running desktop (Windows) |
| 30 | Interactive rotated rectangle editing works | partial | `rotate` and `corner` handles in the rectangle's own axes, frame kept: std `rectangles_circles_and_polygons_are_edited_with_handles`; session `rotated_rectangles_and_circles_are_edited_by_handles`. Same viewer path as row 29 (Linux: vitest against backend-generated fixtures; not run in the built app or e2e (Windows)) |
| 31 | Interactive circle editing works | partial | `center`/`radius` handles; a point input of `std.circle.make` edited by its `point` handle: session `rotated_rectangles_and_circles_are_edited_by_handles`. Same viewer path as row 29 (Linux: vitest against backend-generated fixtures; not run in the built app or e2e (Windows)) |
| 32 | ROI editing supports undo and redo | partial | a drag is one `set_binding`, one revision, one undo step: session `rectangles_are_edited_by_handles_with_undo_and_redo`; desktop `edits a rectangle by dragging a handle: one edit, undone as one`, `edits a rectangle variable by dragging a handle: one set_variable, undone as one` (Linux: vitest against backend-generated fixtures; not run in the built app or e2e (Windows)) |
| 33 | Overlays remain separate from image pixels | done | overlays are `OutputView.overlays` data from registered draw functions ([ADR 0025](adr/0025-overlays-and-handles.md)); the viewer draws them on the canvas after the bitmap, never into the preview; no image operation reads them: core `an_overlay_draws_values_and_values_inside_collections`; session `images_and_overlays_of_subgraph_runs_are_available` |
| 34 | Overlays render in the correct coordinate frame | partial | every overlay names its frame; the viewer draws only those of the image's frame, through its pixel origin and preview scale, and names the others: `overlays.test.ts` (crop origin, subsampled preview, round trip), `spatial.test.ts` (`frame part ≠ image`); std `spatial_types_are_drawn_in_their_frame` (Linux: vitest against backend-generated fixtures; not run in the built app or e2e (Windows)). Open: visual check in the running desktop |
| 35 | Coordinate frames and fixtures can be inspected in the desktop | done | transforms and fixtures are structures in the generic value view and are drawn as axes of their `from` frame (std `spatial_types_are_drawn_in_their_frame`); image frame and origin in the viewer status line (Linux: vitest against backend-generated fixtures). Built app: `e2e/spatial.mjs` checks the image frame in the status line and the fixture drawn as axes over the image (CI run 48289316765 on `02d7141` (GitHub Actions, windows-latest, built debug application driven through WebView2)) |
| 36 | Nested execution image and spatial results can be inspected | partial | `TraceOptions::keep_nested_values` → `RunView::nested_outputs` with image handles and overlays: engine `values_of_nested_runs_are_kept_on_request_and_bounded_like_the_report`; session `images_and_overlays_of_subgraph_runs_are_available`; viewer lists nested images, inspector shows the outputs of the shown subgraph run: `spatial.test.ts` (Linux: vitest against backend-generated fixtures; not run in the built app or e2e (Windows)) |
| 37 | Measurements carry appropriate quantity and unit information | done | pixel measurements are `std.pixel_length` (px) / `std.pixel_area` (px2), physical ones `std.length` / `std.area` in the unit of the calibration; no conversion exists from pixel to physical units, so the types cannot be confused: std `measurements_carry_their_quantity_and_unit` |
| 38 | Physical measurements require appropriate calibration | done | `std.calibration` (frame, positive finite `pixel_size`, invariant); physical nodes take one and fail with `calibration-mismatch` for another frame; `foreground_area` checks it against the image's frame: std `physical_measurements_need_a_calibration_of_their_frame`, `the_foreground_area_of_a_fixtured_region_is_measured_in_square_millimetres` |
| 39 | Tolerance checks distinguish rejected and invalid results | done | `std.measure.within_tolerance` (generic over quantities, compared in the measurement's unit) returns `ok = false` outside the tolerance and fails only when it cannot decide (`invalid-tolerance`, failed inputs): std `a_tolerance_check_rejects_without_failing`. At workflow level: the fixtured-inspection suite tells a short block and debris (`pass` false, completed) from no part and a region off the image (failed with codes) |
| 40 | An independent extension demonstrates spatial extensibility | done | `ov-ext-example` (depends on `ov-core` only, `requires` `openvision.std`) registers `example.annulus` with an invariant, struct nodes, a conversion to `std.region`, an overlay with `center`/`inner`/`outer` handles and `example.annulus.contains`: example `an_annulus_becomes_a_region_with_a_hole`, `an_annulus_is_drawn_and_edited_with_handles`; session `rotated_rectangles_and_circles_are_edited_by_handles` (annulus handle); CLI `an_extension_shape_is_a_region_for_the_standard_nodes`. The fixtured-inspection example measures an annulus ROI placed by a fixture |
| 41 | Spatial values work inside generic collections and subgraphs | done | the example's subgraph `measure` takes `std.region`, `std.fixture`, `std.calibration` and `std.area` inputs and returns the placed region; a `List<std.rotated_rectangle>` variable in frame `part` is measured by a `for_each` body that receives the fixture: CLI `a_list_of_regions_is_measured_in_a_loop`; engine `quantities_and_invariant_types_work_inside_lists` |
| 42 | Spatial values are accessible through machine-readable interfaces | done | `ov inspect --json` names the spatial types of variables and subgraph ports; `ov types --json` gives overlay support and invariants; `ov run --json` gives fixtures as structures with `from`/`to` and units: CLI `spatial_values_are_described_by_the_machine_interface` |
| 43 | Spatial edits can be applied through structured patches | done | a `set_variable` patch moves the ring's inner edge onto the part (the part is then rejected); a ring with inner > outer radius is refused by the type's invariant and the file is unchanged: CLI `spatial_edits_are_applied_through_patches` |
| 44 | Compact workflow representations support spatial information | done | the compact projection shows region and calibration variables with frames and units, region ports of the subgraph and the clipping mode: CLI `the_compact_projection_shows_spatial_values` |
| 45 | The fixtured inspection example executes successfully | done | `examples/fixtured-inspection` (README, images from `make_images.py`): locate, two ROIs in frame `part` (a rotated rectangle and the extension's annulus) placed by the fixture in a subgraph called twice, foreground area in mm² through a calibration, tolerances. Its suite passes 10 of 10 (`ov test`, CLI `the_example_suite_passes`) |
| 46 | Translated and rotated component cases are tested | done | suite cases `translated.pgm` (+40, +22 px) and `rotated.pgm` (+20, +10 px, 35°): block area 1.00 mm² ± 0.03, ring clear |
| 47 | Missing localization and invalid ROI cases are tested | done | suite: no part → failed, `localization-failed`, every output invalid; a part at the edge → failed, `roi-outside-image` (`require_inside`), the block still valid; a calibration of another frame → `calibration-mismatch`; rejected parts (short block, debris) complete with `pass` false. Repeated runs: one session runs eight images in turn (including after failures) and each result equals that of a fresh `ov run`; no fixture of an earlier image is reused: CLI `one_session_inspects_image_after_image_like_the_cli` |
| 48 | CLI and desktop produce equivalent semantic results | done | the session (the desktop's backend) and `ov run` give identical status and outputs for every example image, and the session derives image-frame overlays of the placed regions: CLI `one_session_inspects_image_after_image_like_the_cli`. Built app: `e2e/spatial.mjs` runs nominal, short-block, rotated, debris and missing-part images in the desktop and compares each verdict and status with `ov run --json` (CI run 48289316765 on `02d7141` (GitHub Actions, windows-latest, built debug application driven through WebView2)) |
| 49 | Image ownership remains correct | done | every std node that takes an image leaves its pixels, frame, origin and source untouched; metadata-only outputs share the buffer; new pixels (mask, crop, threshold) keep the acquisition so the input's fixture still fits: std `spatial_nodes_never_change_their_input_images_and_share_pixels_where_they_can`; earlier: core `spatial_metadata_changes_without_copying_pixels`, std `spatial_metadata_propagates_through_image_operations`. Peak memory of a 4000 × 4000 inspection stays within 1 MiB of loading the image ([benchmark-results.md](benchmark-results.md#memory)) |
| 50 | Relevant performance and memory measurements are documented | done | [benchmark-results.md](benchmark-results.md#milestone-4-spatial-operations), measured in the Linux container with `crates/ov-cli/examples/m4_bench.rs`: rasterization (0.15–2.6 ns per covered pixel), localization (about 2 ns per image pixel), transforms (under 1 µs per node), placing regions (about 0.42 µs per vertex: an open performance issue, most of the demonstration's 0.45 ms), peak RSS. M4 closure: regions of 4, 256, 1 024 and 10 000 vertices (`region_bench.rs`, [baseline and findings](benchmark-results.md#regions-of-4-to-10-000-vertices-m4-closure)): the per-vertex cost is the structured value (180–460 ns), compact storage deferred with reasons; rasterizing was O(rows × edges) and now keeps an active-edge list (10 000 vertices: 14.2 → 3.0 ms), identical spans: std `rasterizing_agrees_with_the_point_test_pixel_by_pixel`. Not measured: allocation counts, the Windows machine of the earlier figures |
| 51 | Previous automated tests remain passing | done | at the M4.8 commit (Linux): `cargo test` (headless crates), the four earlier example suites, `pnpm test`; `cargo clippy --all-targets -- -D warnings`. the Tauri shell (`ov-desktop`) was not built in the container; CI on PR #2 and on `main` at `4bdf5d3` (GitHub Actions, windows-latest and ubuntu-latest): headless clippy, tests and the first two example suites on both systems, the desktop shell's clippy and adapter tests and `pnpm tauri build --debug --no-bundle` on both |
| 52 | New backend and frontend tests pass | done | at the M4.8 commit (Linux): new tests of ov-core, ov-std, ov-engine, ov-session, ov-cli and the example extension in `cargo test`; the fixtured-inspection suite (10 of 10); `pnpm check`, `pnpm test` (183 tests), `pnpm build` |
| 53 | Desktop end-to-end scenarios pass on available platforms | done | all nine scenarios pass on windows-latest in CI run 48289316765 on `02d7141` (GitHub Actions, windows-latest, built debug application driven through WebView2): foreground-ratio 70 checks, dimensional-inspection 23, subgraphs 22, branches 28, loops 18, effects 19, components 19, cancel-and-conflict 15, spatial 14; each step fails the build. The web view was unreachable on the hosted runner because wry always sets `AdditionalBrowserArguments`, so a debug build now adds `--remote-debugging-port` from `OV_E2E_DEVTOOLS_PORT`; the scenarios emulate a 1440×900 viewport. Linux: the shell does not build in the container and WebKitGTK has no equivalent driver, so the scenarios run on Windows only; macOS untested |
| 54 | Documentation reflects actual behavior and limitations | done | README status and feature list, the example's README, standard-library (Measurements), execution-model codes, desktop (variable handles, what is not drawn), testing, benchmarking and benchmark results, ADR 0025 open questions, handoff; the desktop rows say which platform verified what |
| 55 | Fixture-relative ROI editing (M4 closure) | partial | A type declares its values poses with `OverlayDefinition::with_placement` (catalog `placement: true`); std transforms and fixtures, and `example.shift` in the example extension, do. `RunView` outputs carry the `placement`; `Session::placements_for(image, frame)` lists the run's poses from a frame to an image's frame, a fixture of another acquisition with `stale-fixture`; `literal_overlays`/`move_handle` take an optional placement: the value is drawn in the image frame and a dragged point is mapped back, so the region keeps its frame (`part`) and type, and a drag stays one `set_binding`/`set_variable`. A shape of another frame is `frame-mismatch` (error kind `placement`). Placements are similarities (translation, rotation, positive uniform scale), so every edit is made in the original frame and stays representable in the original type. Core `a_placement_maps_points_both_ways`, `a_placed_overlay_keeps_every_shape_kind`, `a_type_can_declare_its_values_placements`; std `spatial_types_are_drawn_in_their_frame`; example `a_shift_places_its_frame_and_an_annulus_follows_it`; session `a_part_frame_region_is_edited_over_the_image_through_its_fixture` (fixtured-inspection image); desktop: the viewer resolves the placement, shows it (`through locate.fixture (part→image: …)`), lets the person choose among several and names stale ones: `spatial.test.ts` (Linux: vitest against fake answers). Built app: `e2e/spatial.mjs` starts editing the part-frame `block_roi` over the image and checks that the viewer resolves `through locate.fixture (part→image …)` with nothing left undrawn (CI run 48289316765 on `02d7141` (GitHub Actions, windows-latest, built debug application driven through WebView2)). Open: a handle drag through the placement in the built app (only session and component tests drag) |

## Milestone 4.5 — external agent accessibility and MCP

In progress on `claude/m4.5-agent-access` (draft PR #3). Specification:
[specifications/m4.5-agent-access.md](specifications/m4.5-agent-access.md)
(it also covers the M4 closure: rows 29–36, 48, 50 and 53 above).
Increments: M4.5.1 application service review · M4.5.2 MCP foundation ·
M4.5.3 workflow manipulation · M4.5.4 execution and multimodal access ·
M4.5.5 extension tools and permissions · M4.5.6 demonstration and
evaluation · M4.5.7 verification and release. Delivers the A1/A2 steps of
the [AI-native track](#ai-native-track) that agents need.

| # | Criterion | Status | Evidence / what is missing |
| --- | --- | --- | --- |
| 1 | The existing engine and desktop remain functional | done | Linux container: `cargo test` (all headless crates), the five example suites and `pnpm check/test/build` pass with the M4.5 changes. CI run 48289316765 on `02d7141`: all five jobs green (headless on ubuntu-latest and windows-latest, frontend, Tauri shell on both), and all nine desktop end-to-end scenarios pass in the built application on windows-latest (M4 row 53). The desktop shell changed only in how a debug build opens its debugging port (`OV_E2E_DEVTOOLS_PORT`) and in the placement commands of the M4 closure. macOS untested |
| 2 | An independent MCP server runs without Tauri | done | crate `ov-mcp` (library and binary): stdio through `rmcp` 3.12 (Apache-2.0, official SDK, protocol 2025-11-25 and 2026-07-28); depends on no Tauri, GUI, model, key or network, reads no environment variable. stdio tests start the binary with an empty environment: `a_client_discovers_edits_runs_and_sees_an_image_over_stdio` |
| 3 | Registered nodes, types, functions and extensions are discoverable | done | `catalog_summary`, `search_catalog` (kinds nodes, types, functions, operations, extensions, agent_tools; words, category, extension filters; deterministic paging), `describe`: `the_catalog_is_searched_filtered_and_paged` |
| 4 | Workflow inspection supports targeted retrieval | done | `inspect_workflow` views summary, full, diagnostics, interface, node, neighbourhood (depth, `nodes_omitted`), subgraph, spatial: `inspection_views_are_derived_from_the_document` |
| 5 | Compact graph representations are accessible | done | view `compact` (the read-only projection, marked as never accepted as input): same test; the demonstration reads it |
| 6 | Agents can create and modify workflows programmatically | done | `new_workflow`, `open_workflow`, `edit_workflow` with the session's commands and transaction-local refs, `save_workflow`: `a_patch_is_checked_applied_and_guarded_by_the_revision`; three evaluation tasks solved through MCP (`the_scripted_agent_solves_every_task`) |
| 7 | Multi-operation edits are atomic | done | a patch whose second operation fails changes nothing (revision and name unchanged): same test and the demonstration's "failed atomic patch" |
| 8 | Dry runs do not mutate workflows | done | `dry_run` goes through `Session::check_patch` (`&self`); revision and dirty flag unchanged: same test, demonstration "edit" |
| 9 | Revision conflicts are detected | done | `expected_revision` is required for a change, `undo` and `redo`; a mismatch is `stale-revision` with the current revision: same test; over stdio in `a_client_discovers_edits_runs_and_sees_an_image_over_stdio` |
| 10 | Workflow validation uses the existing engine | done | document validity, diagnostics and patch policies come from the session's compiler; no check in the server: `ov-mcp/src` names no node or type |
| 11 | Workflow execution uses the existing engine | done | `run_workflow` uses `Session::begin_run_with` (new `RunRequest`: inputs, variables, budget, cancellation for one run; `a_run_request_sets_inputs_budget_and_cancellation_for_one_run`), benchmarks `ov_engine::run_benchmark`, suites `ov_engine::run_suite` |
| 12 | Published results are accessible | done | outputs with validity, status, `valid_inspection`, failed nodes; rejected (`pass` false) and invalid (`failed`) runs stay distinct: `a_run_reports_outputs_images_and_spatial_values` |
| 13 | Intermediate image previews are accessible | done | every image output of the last run has a handle; `get_image` returns a PNG as MCP image content: same test; the demonstration previews the input and the intermediate mask |
| 14 | Preview coordinates map correctly to original images | done | `get_image` returns step, source and preview size, frame and origin, with the pixel-centre convention ([mcp.md](mcp.md#images-and-the-preview-mapping)); the test checks step and sizes against the source and the PNG's width; the sampling itself is `encode_preview` (ov-session image tests). Not done: regions of an image |
| 15 | Spatial frames, ROIs and fixtures are accessible | done | view `spatial`, run results list placements and overlay frames, `placements_for_image` (stale fixtures named): `a_run_reports_outputs_images_and_spatial_values`; the demonstration places the part-frame ROI on the rotated part |
| 16 | Structured overlays are accessible | done | `literal_overlays`, `move_handle` (optionally through a placement; changes nothing), overlays of node outputs through `get_output`: `overlays_of_a_literal_are_computed_and_a_handle_moves_without_editing`; frame mismatch is `frame-mismatch` (demonstration) |
| 17 | Workflow tests and benchmarks are accessible | done | `run_tests`, `benchmark_workflow`: `test_suites_and_benchmarks_run_within_limits`; the demonstration runs the example suite (10 of 10) and five timed runs |
| 18 | Cancellation and resource limits are enforced where supported | done | runs and benchmarks: duration and operation caps always, requested budgets, MCP request cancellation stops the run (`cancelling_a_request_stops_the_run` over stdio, `a_budget_and_cancellation_stop_a_run_as_invalid`); limits on documents, pages, previews, iterations, agent tool results. Not supported: budgets and cancellation of test suites (documented) |
| 19 | Agent permissions are explicit and tested | done | profiles read < edit < run < write, roots ([agent-permissions.md](agent-permissions.md)): `the_profile_limits_what_is_listed_and_what_may_be_called`, `a_read_only_server_refuses_to_run` |
| 20 | Unauthorized operations are rejected | done | `permission-denied`, `path-outside-roots` (traversal, absolute paths, a link out of the root, saving outside, a suite naming an outside workflow): `paths_outside_the_roots_are_refused`, `a_test_suite_cannot_name_a_workflow_outside_the_roots`; the evaluation harness refuses tools a task does not allow. Not restricted, documented: files a running workflow opens; extensions are not sandboxed |
| 21 | Extensions can contribute agent tools | done | `AgentToolDefinition`, `Registrar::register_agent_tool`, contained calls, catalog entry ([agent-tools.md](agent-tools.md)); `example.annulus.describe` in the example extension (`ov-core` only): `the_agent_tool_returns_a_checked_literal`, `an_extension_agent_tool_is_a_tool_of_the_server` |
| 22 | No node-specific modifications to the MCP server are required for ordinary new nodes | done | the server lists and describes whatever the registry holds; editing is generic commands; `ov-mcp/src` names no node or type |
| 23 | The automated agent demonstration succeeds using real MCP requests | done | `examples/agent_demo` (and `the_agent_demonstration_succeeds_over_real_mcp`): 40 requests, 49 checks including ten failure cases; Linux container. No language model; Claude Code use not verified |
| 24 | CLI and MCP semantic results agree | done | the demonstration runs the saved workflow with `ov run` and compares six outputs with the MCP run (all equal) |
| 25 | Previous workflow formats remain compatible | done | no format changed in M4.5 (workflow format 3, test format 1, patch format 1); the migration tests pass in `cargo test` |
| 26 | All relevant automated tests pass | done | Linux container: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`, the five example suites, `pnpm check` (0 errors), `pnpm test` (185 tests), `pnpm build`. CI run 48289316765 on `02d7141`: all jobs green, including every `ov-mcp` test on windows-latest (13 of 14 `service.rs` tests, the symbolic-link one being Unix-only) and the desktop e2e scenarios. Windows headless CI found, and this change fixed, a Windows-only path bug in `ov-mcp` |
| 27 | Documentation includes practical client integration instructions | done | [mcp.md](mcp.md): launch, options, Claude Code and generic client configuration, tools, conventions, codes, example requests, scenario; [agent-tools.md](agent-tools.md), [agent-permissions.md](agent-permissions.md), [agent-evaluation.md](agent-evaluation.md), ADR 0026. The Claude Code command follows its documentation and was not run |
| 28 | The updated roadmap explicitly includes annotation, edge AI, anomaly detection, training and reusable function libraries | done | [Later milestones](#later-milestones): annotation (8), edge AI deployment (10), anomaly detection (6.5, 8.5), training (8.5), reusable visual function libraries (11) |
| 29 | Remaining limitations are accurately documented | done | [mcp.md](mcp.md#limitations), [agent-permissions.md](agent-permissions.md#not-restricted-know-before-you-start-a-server), [agent-tools.md](agent-tools.md#not-in-the-contract-yet), [agent-evaluation.md](agent-evaluation.md#not-covered-yet), ADR 0026 open questions |
| 30 | Verified work is committed and pushed to a feature branch | done | `claude/m4.5-agent-access`, draft PR #3; the remote branch head is checked against the local one at each push |

## Milestone 5 — professional vision studio

Specification: [specifications/m5-vision-studio.md](specifications/m5-vision-studio.md).
Branch `claude/m5-vision-studio`, from `main` at `1638969` (PR #3 merged).
Increments M5.0–M5.8 as in the specification. Status: `open`, `partial`
(implemented, part of the evidence missing), `done`, `deferred` (with a
justification and a later roadmap entry).

| # | Criterion | Status | Evidence |
| --- | --- | --- | --- |
| 1 | Outstanding M4 ROI interaction criteria are verified | open | |
| 2 | Actual desktop handle dragging is covered by end-to-end tests | open | |
| 3 | Fixture-relative editing preserves original frame identity | open | |
| 4 | Viewer coordinate mappings remain correct under zoom and pan | open | |
| 5 | High-DPI coordinate behaviour is tested | open | |
| 6 | Large images can be inspected within documented resource limits | open | |
| 7 | Pixel inspection works | open | |
| 8 | Multiple images can be inspected and compared | open | |
| 9 | Synchronised view navigation works where spatially compatible | open | |
| 10 | Intermediate images can be pinned | open | |
| 11 | Image retention is bounded | open | |
| 12 | Overlay layers can be managed | open | |
| 13 | Overlay visibility and ordering work | open | |
| 14 | Overlay styling is configurable | open | |
| 15 | Overlays support appropriate fixture transformations | open | |
| 16 | Overlay selection and hit testing work | open | |
| 17 | Programmable overlay construction nodes work | open | |
| 18 | Conditional overlay styling is possible | open | |
| 19 | Interactive geometry creation works | open | |
| 20 | Interactive geometry editing supports undo and redo | open | |
| 21 | Custom visualisation contributions are demonstrated | open | |
| 22 | Histograms use actual image data | open | |
| 23 | Intensity profiles use actual image data | open | |
| 24 | Exploratory measurements use the existing spatial and unit system | open | |
| 25 | Nested execution values can be inspected | open | |
| 26 | Local variables can be inspected where retained | open | |
| 27 | Breakpoints and supported stepping use the real execution engine | open | |
| 28 | Debugging does not duplicate side effects | open | |
| 29 | Cancellation works during supported debug operations | open | |
| 30 | Automatic recomputation follows explicit execution policies | open | |
| 31 | Obsolete execution results cannot silently replace current results | open | |
| 32 | Datasets can be created and populated | open | |
| 33 | Dataset samples have stable identities | open | |
| 34 | Dataset images can be browsed | open | |
| 35 | Basic sample classification and tags work | open | |
| 36 | Ground truth remains separate from predictions | open | |
| 37 | Selected samples can supply workflow inputs | open | |
| 38 | Dataset playback works with fixture-relative inspections | open | |
| 39 | Lightweight batch execution works | open | |
| 40 | Batch execution is cancellable | open | |
| 41 | Accepted, rejected and invalid batch outcomes remain distinct | open | |
| 42 | Visual node groups do not change execution semantics | open | |
| 43 | Copy and paste preserves valid graph structure | open | |
| 44 | Reusable functions are discoverable and navigable | open | |
| 45 | New semantic operations use shared application services | open | |
| 46 | Relevant new capabilities are accessible through MCP | open | |
| 47 | Resource and permission restrictions remain effective | open | |
| 48 | The end-to-end engineering demonstration succeeds | open | |
| 49 | Existing workflows remain compatible | open | |
| 50 | Existing regression tests pass | open | |
| 51 | New backend and frontend tests pass | open | |
| 52 | Actual desktop end-to-end scenarios pass in CI | open | |
| 53 | Performance and memory measurements are documented | open | |
| 54 | Platform-specific verification is accurately reported | open | |
| 55 | Documentation reflects the actual implementation | open | |
| 56 | Verified implementation increments are committed and pushed | open | |

## Later milestones

Revised 2026-12-09; plans, not commitments. Outline:
[specifications/later-milestones.md](specifications/later-milestones.md).
Milestone numbers are product milestones; the increments inside one
(M4.1–M4.8 and M4.V inside 4, M4.5.1–M4.5.7 inside 4.5) are not.

| Milestone | Content |
| --- | --- |
| 5 | (now specified above) Professional viewer and overlay tooling (overlay construction nodes; contours, masks, heatmaps; measurement annotations; conditional styling; layers with order, visibility, grouping, opacity; selection and hit testing; extension primitives and renderers; development, diagnostic and production categories; programmatic retrieval), debugging (breakpoints, stepping), basic dataset playback |
| 6 | Classical computer vision and OpenCV |
| 6.5 | Portable AI inference: typed tensors, extensible inference backends, ONNX; classification, (oriented) detection, segmentation, anomaly detection, keypoints, pose, OCR, embeddings as ordinary nodes; model registry with metadata, checksums, processing specifications, licences; local and offline |
| 7 | Calibration and precision metrology |
| 8 | Dataset management (import, acquisition, metadata, immutable versions, partitions, quality checks, formats), annotation (labels, boxes, rotated boxes, polygons, masks, keypoints, poses, measurement ground truth, OCR text, anomaly and ignore regions, extension types; review and approval; workflow-driven labelling, propagation) on M4 geometry and overlays, scientific validation and reports |
| 8.5 | Model training in separate workers (open-source frameworks, Anomalib: PatchCore, PaDiM, EfficientAD, FastFlow …), anomaly detection, transfer learning, experiment tracking, evaluation, export, quantisation, approval, controlled retraining, drift detection, AI-assisted labelling, active learning |
| 9 | Advanced benchmarking, robustness and parameter optimisation |
| 9.5 | Embedded multimodal AI engineering assistant (provider-neutral, proposals as undoable batches, same tools as external agents) |
| 10 | Optimised standalone runtime and model packaging; edge AI deployment (inference and inspection on embedded and edge devices, offline) |
| 11 | Dynamic extension loading and isolation (C ABI, WebAssembly, external processes, Python); reusable visual function libraries (node groups, typed functions, templates, versioned components with dependencies, private libraries, import/export, packaging as extensions, per-function tests and benchmarks, agent discovery) |
| 12+ | Industrial cameras, communication (PLC, fieldbus, robots), recipes, HMI, production deployment, advanced acceleration |

## Rejected approaches

See the ADRs. In short: arbitrary JSON as the runtime value model; a separate
edge list alongside per-port parameters; mutable shared images; one crate per
conceptual subsystem from day one.
