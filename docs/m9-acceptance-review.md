# M9 acceptance review

The 150 criteria of
[the specification](specifications/m9-performance-execution-engineering-optimization.md#128-track-150-acceptance-criteria-individually),
one by one. *open*: not shown yet. Nothing is marked done without a test or a
measurement that can be repeated.

## Performance baseline and profiling

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 1 | Reproducible performance methodology exists | open |  |  |
| 2 | Baseline hardware and software are documented | open |  |  |
| 3 | Cold and warm execution are measured | open |  |  |
| 4 | Representative real-world workloads are benchmarked | open |  |  |
| 5 | Per-node timing is available | open |  |  |
| 6 | Nested invocation timing is available | open |  |  |
| 7 | Loop profiling is available | open |  |  |
| 8 | Parallel execution timelines are supported | open |  |  |
| 9 | Preparation and execution timings are distinguished | open |  |  |
| 10 | Critical-path analysis is implemented appropriately | open |  |  |
| 11 | Memory profiling is available | open |  |  |
| 12 | Copy and transfer profiling is available | open |  |  |
| 13 | Diagnostic overhead is measured | open |  |  |
| 14 | Benchmark histories persist | open |  |  |
| 15 | Incompatible benchmark comparisons produce warnings | open |  |  |

## Compact values and resources

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 16 | ADR 0039 is explicitly addressed | open |  |  |
| 17 | Compact geometry representations are benchmarked | open |  |  |
| 18 | Public geometry semantics are preserved | open |  |  |
| 19 | Large point collections are optimized | open |  |  |
| 20 | Large contour collections are optimized | open |  |  |
| 21 | Relevant typed collections are optimized | open |  |  |
| 22 | Numerical precision is preserved | open |  |  |
| 23 | ADR 0061 area semantics remain unchanged | open |  |  |
| 24 | Immutable image sharing is verified | open |  |  |
| 25 | Immutable tensor sharing is verified | open |  |  |
| 26 | Appropriate ROI views are supported | open |  |  |
| 27 | Necessary materialization is explicit | open |  |  |
| 28 | Buffer reuse is safe | open |  |  |
| 29 | Resource ownership is verified | open |  |  |
| 30 | Shared memory is not double-counted misleadingly | open |  |  |
| 31 | Resource retention policies are explicit | open |  |  |
| 32 | Cache memory is bounded | open |  |  |
| 33 | Diagnostic memory is bounded | open |  |  |
| 34 | Large image and mask processing are measured | open |  |  |
| 35 | Resource lifetime regressions are tested | open |  |  |

## Execution planning and parallelism

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 36 | Dependency-aware execution planning exists | open |  |  |
| 37 | Plan preparation is reusable | open |  |  |
| 38 | Plan invalidation is correct | open |  |  |
| 39 | Required-output execution is supported where valid | open |  |  |
| 40 | Pure invariant preparation is reused safely | open |  |  |
| 41 | Independent graph operations can execute concurrently | open |  |  |
| 42 | Eligible independent loop iterations can execute concurrently | open |  |  |
| 43 | Result ordering remains correct | open |  |  |
| 44 | Explicit effects retain required ordering | open |  |  |
| 45 | Stateful operations are handled correctly | open |  |  |
| 46 | Parallel and sequential results are compared | open |  |  |
| 47 | Numerical equivalence requirements are documented | open |  |  |
| 48 | Nested parallelism is bounded | open |  |  |
| 49 | Resource oversubscription is addressed | open |  |  |
| 50 | Parallel failure propagation works | open |  |  |
| 51 | Parallel cancellation works | open |  |  |
| 52 | Parallel resource cleanup is verified | open |  |  |

## Incremental execution

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 53 | Incremental dependency analysis works | open |  |  |
| 54 | Cache eligibility is explicit | open |  |  |
| 55 | Cache identity includes effective configuration | open |  |  |
| 56 | Resource-version identity is included | open |  |  |
| 57 | Model and calibration changes invalidate appropriate results | open |  |  |
| 58 | Backend and device changes invalidate appropriate results | open |  |  |
| 59 | Function changes invalidate appropriate results | open |  |  |
| 60 | Stateful operations are not cached incorrectly | open |  |  |
| 61 | Incremental execution agrees with fresh execution | open |  |  |
| 62 | Cache retention is bounded | open |  |  |
| 63 | Cache statistics are available | open |  |  |
| 64 | Recompute reasons are inspectable | open |  |  |
| 65 | Stale results are prevented | open |  |  |

## Vision pipeline optimization

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 66 | Real-world pattern-search bottlenecks are investigated | open |  |  |
| 67 | ROI-aware processing is verified | open |  |  |
| 68 | Image preprocessing overhead is measured | open |  |  |
| 69 | Inference preparation and session reuse are verified | open |  |  |
| 70 | Postprocessing overhead is measured | open |  |  |
| 71 | Compatible inference outputs can be reused | open |  |  |
| 72 | Historical M6 deferrals assigned to M9 are reconciled | open |  |  |
| 73 | Trained hybrid inspection performance is evaluated | open |  |  |
| 74 | Semantics-preserving and accuracy-changing improvements remain distinct | open |  |  |
| 75 | Actual before-and-after evidence is documented | open |  |  |

## Automatic optimization

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 76 | Persistent optimization studies exist | open |  |  |
| 77 | Exact workflow revisions are recorded | open |  |  |
| 78 | Exact dataset versions are recorded | open |  |  |
| 79 | Typed search spaces are supported | open |  |  |
| 80 | Conditional parameters are supported | open |  |  |
| 81 | Search constraints are validated | open |  |  |
| 82 | Grid search is verified | open |  |  |
| 83 | Random search is verified | open |  |  |
| 84 | Representative local search is verified | open |  |  |
| 85 | Genuine Bayesian optimization is verified | open |  |  |
| 86 | Representative population-based optimization is verified | open |  |  |
| 87 | Search seeds and methodology are recorded | open |  |  |
| 88 | Trial budgets are enforced | open |  |  |
| 89 | Time budgets are enforced | open |  |  |
| 90 | Trial cancellation works | open |  |  |
| 91 | Invalid and failed trials are retained | open |  |  |
| 92 | Trial results are reproducible within documented limitations | open |  |  |
| 93 | Optimization reuses ov-eval | open |  |  |
| 94 | Locked final test data is protected | open |  |  |
| 95 | Original workflows remain unchanged during search | open |  |  |

## Multi-objective and robustness

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 96 | Multiple objectives are supported | open |  |  |
| 97 | Hard constraints are supported | open |  |  |
| 98 | False acceptance can be optimized | open |  |  |
| 99 | False rejection can be optimized | open |  |  |
| 100 | Decision coverage can be constrained | open |  |  |
| 101 | Invalid executions are included appropriately | open |  |  |
| 102 | Explicit business error costs are supported | open |  |  |
| 103 | Pareto candidates are calculated correctly | open |  |  |
| 104 | Candidate selection remains explicit | open |  |  |
| 105 | Statistical confidence is considered | open |  |  |
| 106 | Robustness transformations reuse existing M8 contracts | open |  |  |
| 107 | Worst-condition performance is measurable | open |  |  |
| 108 | Candle illumination robustness is investigated | open |  |  |
| 109 | PCB orientation confounding remains explicitly evaluated | open |  |  |
| 110 | Final candidate evaluation remains separate from development | open |  |  |

## Debugger, experiments and previews

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 111 | Debug execution controls are coherent | open |  |  |
| 112 | Breakpoints and supported conditional breakpoints work | open |  |  |
| 113 | Watch expressions are safe and bounded | open |  |  |
| 114 | Nested execution identities remain inspectable | open |  |  |
| 115 | Recorded execution evidence is bounded | open |  |  |
| 116 | Historical replay does not repeat external effects | open |  |  |
| 117 | Isolated engineering experiments exist | open |  |  |
| 118 | Temporary overrides are explicit | open |  |  |
| 119 | Original workflows remain unchanged during experimentation | open |  |  |
| 120 | Experiment semantic comparison works | open |  |  |
| 121 | Promotion detects revision conflicts | open |  |  |
| 122 | Promotion is explicit and transactional | open |  |  |
| 123 | Preview execution contracts are reusable | open |  |  |
| 124 | Exact and approximate preview modes are distinguishable | open |  |  |
| 125 | Incremental previews preserve semantics | open |  |  |
| 126 | Obsolete previews are cancelled or safely ignored | open |  |  |
| 127 | Preview concurrency is bounded | open |  |  |
| 128 | Preview latency is measured | open |  |  |

## Tasks, projects and frontend performance

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 129 | Shared background task lifecycle exists | open |  |  |
| 130 | Task cancellation semantics are truthful | open |  |  |
| 131 | Task scheduling respects resource budgets | open |  |  |
| 132 | Background task cleanup is verified | open |  |  |
| 133 | Project resource indexing foundations exist | open |  |  |
| 134 | Resource dependency foundations exist | open |  |  |
| 135 | Semantic workflow comparison distinguishes layout changes | open |  |  |
| 136 | Frontend reactive-state bottlenecks are investigated | open |  |  |
| 137 | Graph frame-time distributions are measured | open |  |  |
| 138 | Image-viewer frame-time distributions are measured | open |  |  |
| 139 | Pointer-to-render latency is measured | open |  |  |
| 140 | Large graph performance is measured | open |  |  |
| 141 | Large dataset and mask interaction performance are measured | open |  |  |
| 142 | Responsiveness during background computation is verified | open |  |  |

## Integration and final verification

| # | Criterion | Status | Evidence | Limits |
| --- | --- | --- | --- | --- |
| 143 | Public extension contributions are verified | open |  |  |
| 144 | CLI operations are verified | open |  |  |
| 145 | Actual MCP protocol verification passes | open |  |  |
| 146 | Representative real-world demonstrations are completed | open |  |  |
| 147 | Historical limitations and independent verification status are accurately recorded | open |  |  |
| 148 | M9.25 technical prerequisites are explicitly reconciled | open |  |  |
| 149 | Required final regression and CI pass on the actual final commit | open |  |  |
| 150 | Documentation, acceptance review, roadmap, handoff and remote branch are current | open |  |  |
