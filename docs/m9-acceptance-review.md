# M9 acceptance review

The 150 criteria of
[the specification](specifications/m9-performance-execution-engineering-optimization.md#128-track-150-acceptance-criteria-individually),
one by one. *open*: not shown yet. Nothing is marked done without a test or a
measurement that can be repeated.

## Performance baseline and profiling

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 1 | Reproducible performance methodology exists | done | [examples/performance](../examples/performance/README.md): `measure.mjs` runs builds in turns, one process per round, keeps every raw number and tests the difference (Mann-Whitney); `ov bench --record` does it for one workflow | Small effects (1 to 2 %) in one workload are within the noise of the method, which comparing a build with itself showed |
| 2 | Baseline hardware and software are documented | done | Processor, memory, system, version and commit are in every file of `examples/performance/results` and in every record of `ov bench` | One development computer; CI runners only for the window |
| 3 | Cold and warm execution are measured | done | `measure.mjs`: warm medians and `cold_process_ms`, the first run of a new process with loading the workflow and its models |  |
| 4 | Representative real-world workloads are benchmarked | done | 22 workloads: the examples, generated scenes with up to 1000 parts, and trained or pretrained models on VisA pictures (`workloads.mjs`) | The VisA pictures and trained models are not in the repository; a workload without its files is left out and named |
| 5 | Per-node timing is available | done | `ov profile`, the *Performance* tab; `a_profile_tells_time_that_passed_from_work_done` | Wall-clock time; processor time of a step is not measured on Windows, and the profile says so |
| 6 | Nested invocation timing is available | done | `executions_of_one_node_are_told_apart_and_added_up` (`profile.rs`); every nested run has its own times |  |
| 7 | Loop profiling is available | done | Times by iteration, and the steps that run once for a whole loop (`what_does_not_change_in_a_loop_runs_once`) |  |
| 8 | Parallel execution timelines are supported | done | The report says when a step was ready, when it started and on which thread; `ov profile --trace-file` writes the Trace Event Format |  |
| 9 | Preparation and execution timings are distinguished | done | Session and model preparation are separate in the report (`inference` evidence) and cold from warm in the measurements | Loading of a library by the system is part of the first run |
| 10 | Critical-path analysis is implemented appropriately | done | The longest way through the dependencies, not what was last by chance ([ADR 0076](adr/0076-profiles.md)); `profile.rs` |  |
| 11 | Memory profiling is available | done | `memory` of a profile: logical and backing bytes, by kind; `a_shared_buffer_counts_once` | Memory inside native libraries is listed as not measured |
| 12 | Copy and transfer profiling is available | done | Copies by kind, per thread, given to the step that made them: `copies_are_counted_per_thread`, `what_changing_between_pictures_and_tensors_copies_is_counted` | Copies inside ONNX Runtime and OpenCV cannot be counted |
| 13 | Diagnostic overhead is measured | done | `--diagnostics off` against `full` in `examples/performance/results/stages.json` and benchmark-results.md |  |
| 14 | Benchmark histories persist | done | `ov bench --record DIR`: numbered records (`records_are_numbered_and_say_when_they_cannot_be_compared`) |  |
| 15 | Incompatible benchmark comparisons produce warnings | done | `ov bench-compare` refuses other computers, builds and methods with the reason; same test |  |

## Compact values and resources

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 16 | ADR 0039 is explicitly addressed | done | [ADR 0039, amendment of M9](adr/0039-compact-geometry.md): what it left open is decided and done |  |
| 17 | Compact geometry representations are benchmarked | done | `geometry_bench`, `geometry_gate`: 2 896 instead of 13 780 values for the precision measurement |  |
| 18 | Public geometry semantics are preserved | done | Items of a packed list are built when asked for and equal those of an ordinary one (`ov-core` value tests); all example suites unchanged |  |
| 19 | Large point collections are optimized | done | Points packed since M6; a list is checked against the rules of its type once |  |
| 20 | Large contour collections are optimized | done | OpenCV contours are packed where they are made; 1000 components at 4096 × 3000: see the results |  |
| 21 | Relevant typed collections are optimized | done | Numbers (`ListValue::floats`), keypoints, structures in structures (`PackedField`) | Strings and lists of lists are not packed: no workload showed a need |
| 22 | Numerical precision is preserved | done | 64-bit numbers throughout; `equal.mjs` compares published values exactly |  |
| 23 | ADR 0061 area semantics remain unchanged | done | [ADR 0061](adr/0061-outlines-of-tiny-components.md) untouched; `the_area_quantities_of_a_blob_are_kept_apart` |  |
| 24 | Immutable image sharing is verified | done | `clone_shares_the_buffer`, `a_view_shows_a_part_without_copying_it` |  |
| 25 | Immutable tensor sharing is verified | done | `views_share_the_buffer_and_index_correctly`, `contiguous_slices_are_borrowed_without_copy` |  |
| 26 | Appropriate ROI views are supported | done | A crop is a view of its image unless it is tiny; regions limit search and sampling | A tiny crop (under a few KiB) is copied so that it does not hold a large image |
| 27 | Necessary materialization is explicit | done | `copies` of a step names the kind: for a backend, padding, format; `views_that_cannot_be_used_are_refused_before_opencv` |  |
| 28 | Buffer reuse is safe | done | There is no pool. Buffers are immutable and counted by reference, so none is reused while somebody reads it; inference sessions are reused | Reusing freed buffers was not done: allocation was not among the costs the profiles showed |
| 29 | Resource ownership is verified | done | `unsafe` is forbidden in the whole workspace (`Cargo.toml`) and there is none; ownership is by `Arc` | Libraries underneath (OpenCV, ONNX Runtime and their bindings) have their own |
| 30 | Shared memory is not double-counted misleadingly | done | `a_shared_buffer_counts_once`; `logical` and `backing` are separate numbers |  |
| 31 | Resource retention policies are explicit | done | [ADR 0075](adr/0075-results-used-again.md): one owner and one size per cache; used longest ago goes first |  |
| 32 | Cache memory is bounded | done | 512 MiB in an editor, set per study; `too_large` and *had to make room* are reasons shown |  |
| 33 | Diagnostic memory is bounded | done | Reports through `Host::record`; recordings by values, bytes and events (`what_was_not_kept_is_said_to_be_missing`) |  |
| 34 | Large image and mask processing are measured | done | Workloads at 4096 × 3000, masks and 1000 components; 12-megapixel picture and mask in the window ([interaction-performance.md](interaction-performance.md)) |  |
| 35 | Resource lifetime regressions are tested | done | `a_shared_buffer_counts_once`, reuse tests with bounded caches, `a_panic_in_a_part_reaches_the_caller_and_returns_the_threads` | No test runs for days; that belongs to the runtime (M10) |

## Execution planning and parallelism

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 36 | Dependency-aware execution planning exists | done | [ADR 0073](adr/0073-the-plan-as-data.md), `ov plan`; `a_plan_says_what_waits_for_what_and_why` |  |
| 37 | Plan preparation is reusable | done | A session keeps its plan and what its steps took |  |
| 38 | Plan invalidation is correct | done | `the_identity_of_a_plan_is_what_it_computes` |  |
| 39 | Required-output execution is supported where valid | done | `only_what_is_asked_for_runs_and_the_report_says_so` | Steps with effects always run unless the caller looks only |
| 40 | Pure invariant preparation is reused safely | done | `what_does_not_change_in_a_loop_runs_once`, `a_carried_value_changes_so_what_reads_it_runs_every_time` |  |
| 41 | Independent graph operations can execute concurrently | done | `independent_steps_run_at_the_same_time` | Below 50 µs a step gets no thread |
| 42 | Eligible independent loop iterations can execute concurrently | done | `iterations_that_cannot_see_each_other_run_at_the_same_time` | Not with carried values, an early stop, state or effects: those run in turn |
| 43 | Result ordering remains correct | done | `any_number_of_threads_gives_the_same_report`; whole reports compared in `examples/performance/results/parallel.json` |  |
| 44 | Explicit effects retain required ordering | done | `effects_keep_the_order_of_the_plan` |  |
| 45 | Stateful operations are handled correctly | done | `effects_state_and_chance_are_never_taken_from_the_cache`, `state.rs`; `opencv.video.background` keeps and forgets state |  |
| 46 | Parallel and sequential results are compared | done | `examples/performance/parallel.mjs`: 1, 2, 4, 8 and 16 threads on real inspections |  |
| 47 | Numerical equivalence requirements are documented | done | None is allowed: values are compared exactly ([performance.md](performance.md), `equal.mjs`) | ONNX Runtime may differ between its own versions or devices |
| 48 | Nested parallelism is bounded | done | One budget for the process: `a_lease_gives_what_is_free_and_gives_it_back` ([ADR 0074](adr/0074-one-budget-of-threads.md)) |  |
| 49 | Resource oversubscription is addressed | done | Engine, nodes and parallel parts of nodes share the budget; a run of ONNX Runtime counts its threads in it (`occupy`); OpenCV's are what its build allows | ONNX Runtime keeps the number it was prepared with: others take fewer, it does not |
| 50 | Parallel failure propagation works | done | `the_first_failing_iteration_is_the_one_that_counts`, `a_panic_on_another_thread_fails_its_node_only` |  |
| 51 | Parallel cancellation works | done | `cancelling_stops_every_thread`; time until the answer in `parallel.json` | A native call that runs is not interrupted |
| 52 | Parallel resource cleanup is verified | done | `a_panic_in_a_part_reaches_the_caller_and_returns_the_threads`, `jobs_run_on_other_threads_and_survive_a_panic` |  |

## Incremental execution

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 53 | Incremental dependency analysis works | done | `only_what_a_change_reaches_runs_again`; demonstration D (`incremental.json`) |  |
| 54 | Cache eligibility is explicit | done | `ov plan` and `ov reuse` give the reason for every step |  |
| 55 | Cache identity includes effective configuration | done | `renaming_changes_nothing_and_another_constant_does`; diagnostics asked for are part of the key |  |
| 56 | Resource-version identity is included | done | Files are known by what they hold (`file_key`): `a_file_put_in_the_place_of_another_with_its_size_and_times_is_noticed`, `a_changed_file_is_read_again_and_so_is_what_depends_on_it`; for models the opened resource too (`ov-ai/tests/inference.rs`) | Costs reading the file at every use; a file written within two seconds is not trusted; one exchanged in the moment it is read, with its times put back, is not noticed on Windows |
| 57 | Model and calibration changes invalidate appropriate results | done | `every_file_of_a_model_is_named_so_that_a_replaced_one_is_noticed`; demonstration D replaces statistics, a model and a calibration | Found by that demonstration: a network replaced beside an unchanged model resource had gone unnoticed |
| 58 | Backend and device changes invalidate appropriate results | done | Versions of engine, extensions and backends, and the device asked for, are in the key of a step | A driver updated while the program runs is not noticed |
| 59 | Function changes invalidate appropriate results | done | `what_the_subgraph_does_is_part_of_the_step_that_runs_it` |  |
| 60 | Stateful operations are not cached incorrectly | done | `effects_state_and_chance_are_never_taken_from_the_cache`, `a_state_variable_is_known_by_what_wrote_it` |  |
| 61 | Incremental execution agrees with fresh execution | done | `with_a_cache_every_run_gives_what_it_would_without_one`; demonstration D compares every step with a fresh run |  |
| 62 | Cache retention is bounded | done | As 32 |  |
| 63 | Cache statistics are available | done | `ov reuse`, the *Performance* tab |  |
| 64 | Recompute reasons are inspectable | done | `NodeReport::cache` with the input, setting or file that changed |  |
| 65 | Stale results are prevented | done | As 56 and 57; `file_in_motion` |  |

## Vision pipeline optimization

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 66 | Real-world pattern-search bottlenecks are investigated | done | Pattern search at any angle on PCB pictures: what the profiles found and what was done is in [benchmark-results.md](benchmark-results.md#milestone-9-performance-and-execution) |  |
| 67 | ROI-aware processing is verified | done | Crops are views, the search is limited to its region, warps compute only what is asked for |  |
| 68 | Image preprocessing overhead is measured | done | `examples/performance/results/stages.json` |  |
| 69 | Inference preparation and session reuse are verified | done | `a_model_is_inspected_and_run_with_checked_inputs_and_reused_sessions` |  |
| 70 | Postprocessing overhead is measured | done | `stages.json` |  |
| 71 | Compatible inference outputs can be reused | done | `a_threshold_is_moved_without_running_the_model_again` |  |
| 72 | Historical M6 deferrals assigned to M9 are reconciled | done | M6 13, 25 and 27: `opencv.video.background`, `std.segment.thin_edges`, `std.segment.grow`, `std.segment.colours`, with tests; the rows of [M6](m6-acceptance-review.md) say so | What M6 left to other milestones stays there |
| 73 | Trained hybrid inspection performance is evaluated | done | PCB, trained hybrid: before, after and stage by stage |  |
| 74 | Semantics-preserving and accuracy-changing improvements remain distinct | done | `equal.mjs` for what must not change anything; what changes results is a search with its own evaluation ([optimization.md](optimization.md)) |  |
| 75 | Actual before-and-after evidence is documented | done | [benchmark-results.md](benchmark-results.md#milestone-9-performance-and-execution), raw numbers in `examples/performance/results` |  |

## Automatic optimization

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 76 | Persistent optimization studies exist | done | `optimizations/o0001` of a dataset: definition, workflow as it was, state, one study per trial ([ADR 0077](adr/0077-optimization.md)) |  |
| 77 | Exact workflow revisions are recorded | done | The workflow is copied and its checksum kept; a search refuses to go on when it changed (`optimization-changed`) |  |
| 78 | Exact dataset versions are recorded | done | Only frozen versions, with their checksum |  |
| 79 | Typed search spaces are supported | done | `parameters_are_typed_and_rules_keep_combinations_out`: integer, number, choice, flag, computed; linear, logarithmic, steps, units |  |
| 80 | Conditional parameters are supported | done | A parameter may have a condition in the workflow language; same test |  |
| 81 | Search constraints are validated | done | Rules between parameters; a combination that breaks one is never proposed |  |
| 82 | Grid search is verified | done | `a_grid_visits_every_combination_once`; a grid too large to finish is refused |  |
| 83 | Random search is verified | done | `random_points_are_spread_and_the_same_for_a_seed` |  |
| 84 | Representative local search is verified | done | `a_local_search_walks_to_the_lowest_place_and_ends` (pattern search) | In the candle study it was the weakest after the grid: one start, one valley |
| 85 | Genuine Bayesian optimization is verified | done | Gaussian process with expected improvement, compared with the formula: `the_prediction_is_that_of_the_formula`, `expected_improvement_is_that_of_the_formula` | Costs more per proposal; meant for up to some hundred trials |
| 86 | Representative population-based optimization is verified | done | NSGA-II: `evolution_improves_on_chance`, `several_objectives_give_a_front_not_a_point` |  |
| 87 | Search seeds and methodology are recorded | done | Strategy, its parameters and the seed are in the definition; the seed of each proposal is in its trial |  |
| 88 | Trial budgets are enforced | done | `an_objective_nobody_gave_a_direction_ends_the_search_at_once`, `a_search_finds_what_separates_and_leaves_the_workflow_alone` |  |
| 89 | Time budgets are enforced | done | Seconds for the search and for one trial (`timed out` is a status of its own) | Seen between trials, so one trial more may finish |
| 90 | Trial cancellation works | done | `one_program_at_a_time_and_another_can_stop_it`, `a_stopped_search_goes_on_as_if_it_had_not_been` |  |
| 91 | Invalid and failed trials are retained | done | `trials_without_a_result_stay_with_their_reason` |  |
| 92 | Trial results are reproducible within documented limitations | done | Same seed and trials give the same proposals; workflow, data, software and, where time counts, computer must be the same | Times differ from run to run, so a search with time as an objective does not repeat exactly |
| 93 | Optimization reuses ov-eval | done | A trial is an ordinary study of `ov-eval`; there is no second way to evaluate |  |
| 94 | Locked final test data is protected | done | Refused in the service, whoever asks: `what_is_locked_is_never_searched_with`, `a_locked_partition_is_refused_whoever_asks` | A partition nobody locked can be searched with; using it is recorded |
| 95 | Original workflows remain unchanged during search | done | `a_search_finds_what_separates_and_leaves_the_workflow_alone` |  |

## Multi-objective and robustness

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 96 | Multiple objectives are supported | done | `objectives_stay_apart_and_conditions_are_weighted_openly`; candle study with five |  |
| 97 | Hard constraints are supported | done | Gates of `ov-eval`; `requirements_come_first_and_failures_last` |  |
| 98 | False acceptance can be optimized | done | Demonstrations E and F ([examples/optimization](../examples/optimization/README.md)) |  |
| 99 | False rejection can be optimized | done | As 98 |  |
| 100 | Decision coverage can be constrained | done | `acceptance.undecided` as a requirement or an objective (demonstration F) | It has no good direction of its own; a search must say one |
| 101 | Invalid executions are included appropriately | done | The share of runs without a result is always limited and shown |  |
| 102 | Explicit business error costs are supported | done | `cost.mean` with prices the person gives; none is assumed (`conditions_are_combined_as_said`) |  |
| 103 | Pareto candidates are calculated correctly | done | `the_front_is_what_nothing_is_better_than` |  |
| 104 | Candidate selection remains explicit | done | `ov optimize select` needs a trial and a reason; it changes no file (`a_choice_is_a_patch_and_the_final_test_is_apart`) |  |
| 105 | Statistical confidence is considered | done | Intervals at every value; the analysis warns that the best of many is partly the luckiest (`chosen-by-the-same-samples`) | No correction for the number of trials is applied: the final test on other samples is the answer to that |
| 106 | Robustness transformations reuse existing M8 contracts | done | Levels of a study with the transformations of M8 |  |
| 107 | Worst-condition performance is measurable | done | `worst`, `spread`, `mean` with written weights; every condition stays visible |  |
| 108 | Candle illumination robustness is investigated | done | [examples/optimization](../examples/optimization/README.md#candles-under-other-light): thirteen ways under eleven conditions, and why: one gray level of 255 spoils the small network; one that began with SqueezeNet keeps 0.78 in the worst condition | Changed pictures, not another lamp; compared on pictures seen before. Nothing is claimed for production |
| 109 | PCB orientation confounding remains explicitly evaluated | done | Every held-out board as taken and turned: [examples/optimization](../examples/optimization/README.md) | The confounding is measured, not solved: VisA has no defective boards taken the other way up in number |
| 110 | Final candidate evaluation remains separate from development | done | `ov optimize evaluate` is another operation with its own record; `a_choice_is_a_patch_and_the_final_test_is_apart` |  |

## Debugger, experiments and previews

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 111 | Debug execution controls are coherent | done | `debugging.rs` (14 tests), `debugging.mjs`, `engineering.mjs` | Under the debugger a run does one thing at a time |
| 112 | Breakpoints and supported conditional breakpoints work | done | `a_condition_decides_whether_a_breakpoint_pauses`, `a_breakpoint_can_name_the_iteration`, `a_run_can_pause_where_anything_fails_or_the_part_is_rejected` |  |
| 113 | Watch expressions are safe and bounded | done | `watches_show_values_here_or_in_the_graphs_around_and_change_nothing`; at most 64, in the workflow language, without effects |  |
| 114 | Nested execution identities remain inspectable | done | Paths such as `each[2]/positive` in debugger, recordings and profiles |  |
| 115 | Recorded execution evidence is bounded | done | `what_was_not_kept_is_said_to_be_missing`; values, bytes and events have limits |  |
| 116 | Historical replay does not repeat external effects | done | `a_recording_is_looked_at_without_doing_anything_again`; running it again is another operation and refuses effects |  |
| 117 | Isolated engineering experiments exist | done | `an_experiment_leaves_the_document_alone` ([ADR 0079](adr/0079-experiments-and-previews.md)); demonstration H |  |
| 118 | Temporary overrides are explicit | done | Run values and edits are listed in the experiment; `ov experiment show` |  |
| 119 | Original workflows remain unchanged during experimentation | done | Same test; demonstration H compares the file before and after |  |
| 120 | Experiment semantic comparison works | done | Output by output by the identity of values |  |
| 121 | Promotion detects revision conflicts | done | `a_change_is_tried_and_taken_over_only_where_it_was_looked_at`; `stale-content` in demonstration H |  |
| 122 | Promotion is explicit and transactional | done | Chosen changes become one patch and one undo step |  |
| 123 | Preview execution contracts are reusable | done | `Session::preview`, used by window, command line and MCP; `preview.rs` |  |
| 124 | Exact and approximate preview modes are distinguishable | done | `level` and `authoritative` in every answer; only `full` that left nothing out is authoritative |  |
| 125 | Incremental previews preserve semantics | done | `preview.rs` compares with a full run |  |
| 126 | Obsolete previews are cancelled or safely ignored | done | `what_was_replaced_before_it_started_never_runs`; an answer of another revision is refused |  |
| 127 | Preview concurrency is bounded | done | `what_runs_is_asked_to_stop_and_only_one_runs_at_a_time` |  |
| 128 | Preview latency is measured | done | `examples/performance/results/previews.json`, [performance.md](performance.md#previews) |  |

## Tasks, projects and frontend performance

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 129 | Shared background task lifecycle exists | done | `ov-tasks` ([ADR 0080](adr/0080-tasks.md)); studies, searches, trainings and indexes are tasks whoever starts them |  |
| 130 | Task cancellation semantics are truthful | done | `stopping_is_asked_for_and_then_happens_or_does_not` |  |
| 131 | Task scheduling respects resource budgets | done | `budgets_hold_and_nothing_waits_for_ever`, `the_urgent_go_first_and_a_person_does_not_wait_for_the_rest` | Memory as far as a task says what it needs |
| 132 | Background task cleanup is verified | done | `closing_stops_what_runs_and_takes_nothing_new`, `records_outlive_the_program_and_do_not_claim_to_run` |  |
| 133 | Project resource indexing foundations exist | done | `a_project_is_read_again_only_where_it_changed`, `the_examples_are_a_project` ([projects.md](projects.md)) |  |
| 134 | Resource dependency foundations exist | done | `a_project_says_what_uses_what` | What depends on what, not what will change in behaviour |
| 135 | Semantic workflow comparison distinguishes layout changes | done | `ov compare`: by identifiers; a change of places alone is said to be one |  |
| 136 | Frontend reactive-state bottlenecks are investigated | done | [interaction-performance.md](interaction-performance.md#what-was-found-and-what-was-done) |  |
| 137 | Graph frame-time distributions are measured | done | `interaction.mjs` in CI: 50 to 1000 nodes, 50th, 95th and 99th percentile | CI runner without a graphics card; nobody measured a desk computer |
| 138 | Image-viewer frame-time distributions are measured | done | Same: 12 megapixels, zoom, pan, region | As 137 |
| 139 | Pointer-to-render latency is measured | done | From the event to the end of its frame | Not what the compositor and the screen add |
| 140 | Large graph performance is measured | done | 500 and 1000 nodes, before and after | As 137 |
| 141 | Large dataset and mask interaction performance are measured | done | 2000 samples scrolled, a mask painted | As 137 |
| 142 | Responsiveness during background computation is verified | done | Zoom and drag while a 12-megapixel workflow computes; `engineering.mjs`, `optimization.mjs` work while a search runs | As 137 |

## Integration and final verification

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 143 | Public extension contributions are verified | done | The example extension: a search strategy (`bisect.rs`), a smaller preview and prepared node (`contrast.rs`), what a difference of its resource means, steps that name their files; `ov-core` is its only dependency | Compiled in. Dynamic loading remains M11 |
| 144 | CLI operations are verified | done | `crates/ov-cli/tests/{performance,optimize,workbench}.rs` |  |
| 145 | Actual MCP protocol verification passes | done | `crates/ov-mcp/tests`: the 18 abilities of the specification through `workbench_*`, `optimize_*` and `benchmark_workflow`, also over the real protocol (`stdio`); an agent cannot take an experiment over, approve or release |  |
| 146 | Representative real-world demonstrations are completed | done | Two studies on real pictures (candles: light and settings; boards: turned ones, ones that were not found), searches with single and several aims on them, a recorded and stepped inspection, incremental runs of a trained inspection: [examples/optimization](../examples/optimization/README.md), [benchmark-results.md](benchmark-results.md#milestone-9-performance-and-execution) | Public pictures, no factory; the window is shown by CI scenarios, nobody sat at it |
| 147 | Historical limitations and independent verification status are accurately recorded | done | Below; [m6](m6-acceptance-review.md), [m7](m7-acceptance-review.md), [m8.5](m8.5-acceptance-review.md) reviews. **No independent check of M9 took place** |  |
| 148 | M9.25 technical prerequisites are explicitly reconciled | done | [m9.25-handoff.md](m9.25-handoff.md) | The redesign itself is not begun |
| 149 | Required final regression and CI pass on the actual final commit | done when the run on the last commit has passed | Everything of §134 that runs on this computer passed on the last change of code; the totals are those of the test summaries: workspace 1450 passed, 0 failed, 1 ignored; ONNX Runtime 18; OpenCV 346; hybrid 7; worker 25; trainings 16; 45 example suites; interface 443. Earlier statements of 1 454 and 1 456 counted lines that end in "ok" and were too high. The last commit and its CI run stand in [the pull request](https://github.com/UnknownAPI/OpenVision/pull/11), not here: this file is part of that commit. It was merged only after that run had passed | Desktop scenarios run in CI only |
| 150 | Documentation, acceptance review, roadmap, handoff and remote branch are current | done | This review, [report](m9-report.md), [roadmap](roadmap.md), [handoff](handoff.md), [M9.25 handoff](m9.25-handoff.md); the remote branch equals the local one |  |

## What earlier milestones left, and where it stands

| From | What | State |
| --- | --- | --- |
| M6, 13 | Pattern for OpenCV operations that keep state | done in M9: `opencv.video.background` |
| M6, 25 | Thinning of edges as a node | done in M9: `std.segment.thin_edges` |
| M6, 27 | Region growing, segmentation by colour | done in M9: `std.segment.grow`, `std.segment.colours` |
| M6, 17 | Float64 pixels and more than four channels | open: when an operation needs them |
| M6, 21 | Bayer demosaicing | open: M12, with cameras |
| M6, 31 to 33 | Desktop scenarios of features and registration; matches across two views | open: follow-ups of M6, not given to M9 |
| M6, 74 | Window driven on Linux and macOS | open: when there is a way to drive it there; it is built on both |
| M6.5, 92 | Independent extension package, loaded while running | open: M11 |
| M7, 93 and 94 | Reference lengths and a physical part measured independently | open: **M12 at the latest** |
| M8.5 | Training on a graphics card | open: **M17 at the latest**, approved 2026-12-13 |

ADR 0039 (compact geometry) was open too and is decided and done; ADR 0061 (what
an area means) is unchanged.

## Who has checked what

- **Nobody but the author has checked M9.** No review by a person or another
  program took place, and none is claimed. Tests, measurements and this table
  come from the same hands.
- The independent showcase of M6.5 is as it was accepted. Its workflows are among
  those compared between M8.5 and M9; its branch and folder were not touched.
- The window ran in CI only. Its speed was measured on a runner without a graphics
  card; how it feels on a desk has not been judged by a person.
- Numbers on VisA pictures say what those pictures show. The held-out ones of the
  earlier milestones had been seen before.
