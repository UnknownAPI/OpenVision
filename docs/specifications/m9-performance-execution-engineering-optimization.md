# Milestone 9 — Performance, Execution and Engineering Optimization

Specification as given by the project owner on 2026-12-13. Every requirement is
kept in its section and under its number; lists were only joined into sentences.
The 150 acceptance criteria of section 128 are verbatim. *Design direction* at the
end is the implementer's. Status lives in
[../m9-acceptance-review.md](../m9-acceptance-review.md) and
[../roadmap.md](../roadmap.md), never here. Part I closed
[M8.5](../m8.5-acceptance-review.md).

Standing restriction: the desktop application is **not** driven or automated on
the development machine. Its scenarios run in CI only.

### 1. Mission

Continue developing OpenVision into a comprehensive, fully open-source,
extensible industrial machine vision integrated development environment.
Repository:

**https://github.com/UnknownAPI/OpenVision**

The next milestone is:

**M9 — Performance, Execution and Engineering Optimization**

M9 must establish a high-performance execution architecture, professional
profiling infrastructure, scientifically controlled automatic optimization,
responsive preview execution, advanced debugging foundations, isolated
engineering experiments and background task coordination.

It must also establish the technical foundations required by: M9.25 —
Comprehensive UI/UX Redesign and Professional Product Experience; M9.25
supplementary Integrated Engineering Experience specification; M9.5 — Embedded
Multimodal AI Engineering Assistant; M10 — Optimized Standalone Runtime.

## Part I — M8.5 final acceptance

### 2. GPU training verification deferral

I explicitly approve deferring actual GPU training verification to M17 at the
latest. Perform verification earlier if suitable hardware becomes available.
This deferral concerns actual hardware execution evidence, not the underlying
GPU training architecture.

Preserve and verify all implemented: GPU capability discovery; Device
configuration; Device compatibility validation; Strict device-selection
policies; Training worker device integration; Structured unsupported-device
diagnostics; Resource management; Appropriate precision configuration;
GPU-related configuration persistence.

Do not claim that GPU training has been successfully verified merely because
the architecture supports it or a framework reports device capabilities. A
strict GPU request must not silently fall back to CPU. Record the exact
remaining verification obligations for M17.

Include: Actual weight updates on GPU; Actual device placement; CPU versus GPU
numerical comparison; Mixed-precision training where supported; GPU memory
usage; Training throughput; Cancellation; Checkpoint creation; Checkpoint
restoration; Model export; Exported-model inference; Representative real-image
training.

The approval does not authorize paid compute, cloud account creation, GPU
driver installation or substantial system-wide changes.

### 3. Final M8.5 CI

The latest reported commit is: `43f966e` The previous successful CI result was
17/17 jobs on: `9ef4c25` The latest CI must verify the correction to the macOS
remote-worker cleanup timing test. Investigate and verify the actual final CI
result. Do not treat the earlier successful commit as sufficient evidence for
the latest commit.

Confirm: Required CI jobs pass; The cleanup requirement remains unchanged; No
meaningful assertions were weakened; No uncontrolled retries conceal a real
failure; All generated artifacts remain current; Local and remote branch heads
match; The working tree is clean.

Do not merge while required CI remains unsuccessful.

### 4. Reconcile the acceptance review

Reconcile all 120 M8.5 acceptance criteria individually.

The expected final status is: 119 completed; One explicitly approved
hardware-verification deferral.

Verify that this matches the actual evidence. Do not automatically mark a
criterion complete merely because this expected count was stated. Report any
additional incomplete requirements.

Reconcile historical deferrals, particularly: M6.5 criterion 67 concerning
genuine industrial anomaly-model families; M6.5 criterion 92 assigned to M11;
M6.5 criterion 95 previously accepted within its documented representative
industrial anomaly scope; M7 physical validation criteria 93 and 94, due no
later than M12; M8 criterion 71 concerning actual pretrained interactive
segmentation.

Preserve the exact evidence and approval history. Do not silently cancel
historical requirements.

### 5. Scientific limitations

Preserve the reported limitations prominently.

**Candle classification**

The reported 96% accuracy does not establish robustness under changed
illumination.

**PCB classification**

The reported 87% accuracy is confounded by PCB orientation. Do not present
orientation recognition as genuine defect-recognition capability.

**Defect segmentation**

Preserve the actual metric definitions and reported results. Do not describe
an overlap metric as IoU or Dice unless that is its actual definition.

**Individual defect detection**

The reported 12% detection result is insufficient for dependable industrial
defect detection. Preserve failure cases and dataset limitations.

**Hybrid inspection**

Document the complete outcome distribution.

The reported counts are: One defective sample accepted; Four normal samples
rejected; Eleven samples without a decision.

Provide the complete confusion and outcome matrices.

Report: Decision coverage; Conditional accuracy among decided samples;
Unconditional correct-decision rate; False acceptance; False rejection;
Invalid executions; Unknown outcomes; Manual-review outcomes.

Do not use selective denominators to conceal inspection failures.

**Active learning**

Five successful comparisons against random selection are encouraging but do
not establish general superiority. Preserve the actual experimental
methodology and uncertainty.

### 6. Locked test-set integrity

Review whether any of the following were influenced by previously observed
locked test results: Model architecture selection; Training configuration;
Quantization configuration; Anomaly thresholds; Classical inspection
parameters; Hybrid inspection parameters; Active-learning strategy selection.

Repeatedly evaluating candidate models on a locked final test partition and
selecting the best candidate invalidates the claim that the test remained
independent of development. If this occurred, report it explicitly. Preserve
the results as development or historical benchmark evidence. Use genuinely
unused evaluation data when available. Do not relabel compromised evaluation
evidence as independent. Do not silently change thresholds or models to
improve final reported test results.

### 7. Quantization verification

Preserve the exact corrected reduced-range INT8 configuration.

Document: Quantization method; Calibration dataset; Tensor types; Effective
integer range; Supported operators; Runtime version; Processor architecture;
Actual numerical verification; Actual inference performance; Accuracy and
error-rate changes.

Do not claim compatibility with every possible processor. Distinguish verified
processors from theoretically supported configurations. Preserve the original
and corrected model versions.

### 8. Independent and human verification

Record accurately that independent showcase verification did not occur. Do not
claim independent approval. Preserve the five actual CI screenshots of the
Training Studio for human review. Do not claim that all screenshots have been
reviewed if only one was opened. The absence of an independent showcase
response does not block M8.5 acceptance when mandatory software verification
succeeds and the limitation is explicitly recorded. Actual graphical
functionality and human usability approval remain distinct.

### 9. M8.5 merge authorization

Once required final CI passes and the acceptance review is reconciled, you are
explicitly authorized to merge the M8.5 pull request. Determine the actual PR
number from the repository. Do not assume the number. Before merging:

1. Record the approved GPU verification deferral.
2. Finalize the acceptance review.
3. Update the roadmap.
4. Update the handoff.
5. Update the PR description.
6. Commit and push all intended changes.
7. Verify required CI on the actual final branch head.
8. Verify the intended PR diff.
9. Mark the PR ready for review.
10. Confirm that no unresolved correctness or data-loss defects remain.

Then:

11. Merge the authorized M8.5 PR.
12. Synchronize the local repository with main.
13. Verify local and remote main match.
14. Record the actual merge commit.
15. Confirm a clean working tree.

Do not force-push. This authorization applies only to M8.5.

### 10. Begin M9 immediately

After successful M8.5 acceptance and merge:

1. Synchronize with main.
2. Record the baseline commit.
3. Create a dedicated feature branch.
4. Open a new draft pull request.
5. Establish the authoritative M9 specification.
6. Create the acceptance review.
7. Record baseline tests and benchmarks.
8. Begin implementation.

Suggested branch: `claude/m9-performance-engineering-optimization` Suggested
specification:
`docs/specifications/m9-performance-execution-engineering-optimization.md` You
are authorized to begin M9 without additional approval after the M8.5 merge.
Do not merge M9 without separate explicit authorization. Do not begin the full
M9.25 redesign.

## Part II — M9 objectives and architecture

### 11. Complete M9 scope

M9 consists of the following major workstreams: A. Performance baseline and
measurement infrastructure. B. Professional execution profiling. C. Compact
values, geometry and resource representation. D. Memory allocation and buffer
optimization. E. Dependency-aware execution planning. F. Safe parallel
execution. G. Incremental recomputation and caching. H. Classical vision and
inference pipeline optimization. I. Automatic parameter optimization. J.
Multi-objective and robustness optimization. K. Debugger and recorded
execution foundations. L. Isolated engineering experiments. M. Live preview
execution infrastructure. N. Background task coordination. O. Project indexing
and semantic comparison foundations. P. Frontend interaction performance. Q.
Extension, CLI and MCP integration. R. Real-world demonstrations, regression
and acceptance. These workstreams must form a coherent architecture. Do not
implement unrelated optimization mechanisms that compete with one another.

### 12. Read the authoritative specifications

Before implementation, read: CLAUDE.md; Product vision; Architecture
documentation; Roadmap; Handoff; Existing milestone specifications; M6 and
M6.5 acceptance reviews; M7 calibration specification; M8 dataset and
validation specification; M8.5 training specification; Complete M9.25 UI/UX
specification; M9.25 supplementary integrated engineering experience
specification; Existing interaction catalogue; Existing 19-point usability
problem inventory; AI-native architecture; Extension SDK documentation;
Performance ADRs; Real-world showcase reports.

In particular, review ADR 0039 concerning compact geometry representation.
Preserve ADR 0061 concerning area semantics. Review the actual repository
implementation rather than designing from documentation alone.

### 13. Architectural invariants

Preserve: Rust authoritative semantic execution; Strongly typed values; Stable
resource identities; Immutable resource versions; Explicit spatial coordinate
frames; Explicit measurement units; Calibration integrity; Annotation
provenance; Dataset integrity; Revision-aware transactions; Deterministic
workflow semantics; Explicit effects and state; Shared desktop, CLI and MCP
services; Public extension contracts; Existing workflow compatibility;
Optional OpenCV, ONNX and training dependencies; Headless execution; Local and
offline operation.

The central engine must not become dependent on a particular inference
framework, UI implementation or optimization algorithm. Performance
improvements must not silently alter numerical or semantic behavior.

## Part III — Performance philosophy

### 14. Separate optimization categories

Distinguish three fundamentally different optimization categories.

**Semantics-preserving execution optimization**

Examples: Eliminate unnecessary copies; Reuse immutable buffers; Improve
geometry representation; Parallelize independent pure operations; Cache
unchanged results; Reduce scheduling overhead.

These should preserve workflow results according to documented equivalence
requirements.

**Configuration optimization**

Examples: Change thresholds; Adjust morphology kernels; Select model versions;
Modify search regions; Change inference resolution.

These may alter inspection behavior and require explicit experiments and
validation.

**Approximate execution**

Examples: Reduced-resolution previews; Approximate geometric operations;
Quantized models; Reduced search spaces.

These must be explicitly identified and evaluated. Do not mix these
categories. Do not present an accuracy-changing configuration change as an
ordinary engine optimization.

### 15. Establish baseline performance

Before changing execution architecture, establish reproducible baseline
measurements.

Record: Hardware; CPU; Core count; Available memory; Operating system;
Compiler version; Build profile; Enabled features; Backend versions; Thread
configuration; Dataset and model identities; Workflow revisions; Input
dimensions; Resource preparation policy; Diagnostic policy.

Measure both cold and warm execution. Do not compare debug builds against
release builds as evidence of an implementation improvement.

### 16. Representative workloads

Use existing real-world and synthetic examples.

Include: PCB inspection; Capsule inspection; Candle anomaly inspection;
Surface inspection; OCR; Barcode reading; Pattern localization; Caliper
measurements; Circle fitting; Multiple-component inspection; Calibration-aware
metrology; Deep-learning inference; Trained hybrid inspection; Dataset
evaluation; Mask processing; Large geometry collections; Nested reusable
functions; Large graphs; Repeated execution.

Use representative resolutions: 640 × 480; 1920 × 1200; 4096 × 3000.

Include additional resolutions where appropriate.

### 17. Measurement methodology

Measure: Wall-clock latency; CPU time; Throughput; Median; p95; p99 where
sample count supports it; Variability; Peak memory; Retained memory;
Allocation count; Copied bytes; IPC transfer volume; Cache hit and miss rates;
Scheduling overhead; Backend preparation; Inference; Postprocessing.

Use sufficient warmup and repetition. Do not run competing CPU-intensive tests
during timing measurements. Do not claim a performance improvement from
statistically indistinguishable measurements. Preserve raw benchmark data.

## Part IV — Professional execution profiling

### 18. Shared profiler architecture

Create or extend a public profiling architecture.

The profiler must support: Entire workflows; Individual nodes; Reusable
functions; Nested invocations; Control-flow branches; Loops; Parallel tasks;
Resource preparation; Backend execution; Memory operations; Cache operations.

Profiling must use actual execution identities. Do not identify nested
operations only by node display name.

### 19. Execution timing

Capture appropriate: Ready time; Scheduled time; Start time; End time; Waiting
time; Execution duration; Resource preparation duration; Backend duration;
Serialization duration; Diagnostic duration.

Distinguish measured wall-clock duration from CPU time. For concurrent
execution, do not sum overlapping wall-clock durations and present that as
total runtime.

### 20. Invocation-aware profiling

Preserve: Workflow identity; Workflow revision; Run identity; Function
identity; Invocation identity; Node identity; Loop iteration; Component
identity where available.

Support aggregate and individual invocation inspection. A function called 100
times should expose both aggregate cost and representative expensive
invocations.

### 21. Execution timeline

Provide a structured execution timeline.

Represent: Sequential operations; Concurrent operations; Waiting; Dependency
constraints; Resource contention; Backend transfers; Cancellation; Failures.

Prepare the professional timeline presentation for M9.25. Implement sufficient
current UI and programmatic access for actual profiling verification.

### 22. Critical path analysis

Investigate critical-path analysis for appropriate execution plans.

Identify: Operations determining total latency; Independent branches;
Parallelizable work; Resource bottlenecks; Synchronization costs; Expensive
repeated invocations.

Do not assume the longest individual node is necessarily the most important
optimization target. Distinguish theoretical parallelism from observed
execution.

### 23. Memory profiling

Provide appropriate visibility into: Image buffers; Tensor buffers; Mask
resources; Geometry collections; Cached values; Diagnostic resources; Model
sessions; Calibration maps; Temporary allocations.

Distinguish: Logical resource size; Shared backing allocation; Resident
memory; Retained resources; Peak process memory.

Do not count shared backing memory repeatedly as independent physical
allocations. Report unsupported measurement categories honestly.

### 24. Copy and transfer profiling

Measure important copies and transfers.

Examples: Image cloning; ROI materialization; Contiguous conversion;
Pixel-format conversion; CPU-to-backend transfers; Backend-to-CPU transfers;
Image-to-tensor conversion; Tensor-to-image conversion; Desktop IPC transfer.

Identify whether operations borrow, share, view or materialize data. Do not
promise zero-copy operation where actual backend requirements force copies.

### 25. Diagnostic overhead

Preserve diagnostic levels.

Measure: Diagnostics disabled; Summary diagnostics; Detailed diagnostics;
Interactive debugging; Recorded execution.

Verify semantic results remain unchanged across diagnostic levels. Do not
remove required outputs merely to reduce diagnostic overhead.

### 26. Benchmark history

Create persistent benchmark records.

Record exact: Workflow revision; Resource versions; Hardware; Build; Backend
configuration; Measurement methodology; Timing results; Memory results.

Support comparing compatible benchmark runs. Clearly warn when runs are not
directly comparable. Prepare future performance regression dashboards.

## Part V — Compact typed values and geometry

### 27. Resolve ADR 0039

Investigate the previously documented excessive overhead of geometry
representations. The objective is to improve memory efficiency and processing
performance while preserving the public typed geometry semantics. Review
actual allocation and representation costs. Do not assume historical benchmark
ratios remain current.

Evaluate appropriate: Compact native representations; Packed geometry arrays;
Shared immutable storage; Contiguous coordinate buffers; Efficient typed
collection representations; Structure-of-arrays layouts where beneficial;
Backend-compatible representations.

Select an implementation based on evidence.

### 28. Preserve public semantics

Optimize internal representations without introducing incompatible public
geometry types unnecessarily.

Preserve: Points; Lines; Circles; Ellipses; Rectangles; Rotated rectangles;
Polygons; Polygon holes; Polylines; Regions; Coordinate frames; Units;
Validity constraints.

Maintain extension compatibility or provide explicit migration where
necessary. Do not sacrifice geometric precision for memory savings.

### 29. Geometry collections

Optimize large collections of: Feature points; Contours; Detected objects;
Measurement points; Caliper samples; Polygon vertices; Region boundaries;
Keypoints; Spatial annotations.

Measure: Construction; Traversal; Transformation; Filtering; Serialization;
Resource sharing; Peak memory.

Include realistic large geometry populations.

### 30. Preserve area semantics

Preserve the established distinction between: Pixel count; Occupied pixel-cell
area; Contour area; Pixel-cell boundary geometry; Mapped area; Calibrated
physical area.

Do not change area definitions as a side effect of introducing compact
representations. Verify thin regions, single-pixel regions, holes, diagonal
connectivity and perspective mappings.

### 31. Efficient typed collections

Investigate representation improvements for: Homogeneous lists; Optional
values; Tuples; Structs; Results; Numerical arrays; Geometry arrays; Nested
typed collections.

Avoid excessive per-element allocation. Preserve generic type inference and
registered capabilities. Do not replace typed values with unvalidated byte
buffers.

## Part VI — Memory and resource optimization

### 32. Immutable shared resources

Improve sharing of immutable resources.

Include: Images; Masks; Tensors; Geometry collections; Calibration maps; Model
resources; Intermediate outputs.

Use appropriate ownership and lifetime mechanisms. Ensure references remain
valid for their documented lifetime. Do not expose unsafe mutation through
shared resources.

### 33. ROI views

Investigate efficient image ROI views.

Support appropriate: Cropped views; Strided views; Shared backing buffers;
Spatial metadata; Coordinate mappings.

Materialize contiguous buffers only when required. Preserve correct behavior
for neighborhood operations near ROI boundaries. A borrowed ROI must not
incorrectly expose pixels outside its intended semantic region.

### 34. Buffer reuse

Investigate appropriate: Reusable allocations; Buffer pools; Scratch buffers;
Temporary tensor storage; Reusable mask storage.

Respect: Type; Dimensions; Alignment; Device; Ownership; Lifetime; Concurrent
access.

Prevent stale data exposure. Do not return a buffer to a pool while another
resource still references it.

### 35. Resource lifetime analysis

Establish appropriate lifetime management.

Release intermediate resources when: No downstream consumer requires them; No
diagnostic policy retains them; No debugger requires them; No cache entry owns
them; No user-pinned result references them.

Do not prematurely release resources needed for historical evidence. Use
explicit pinning and retention budgets.

### 36. Bounded memory policies

Support configurable appropriate: Working memory budgets; Cache budgets;
Diagnostic budgets; Preview budgets; Recorded execution budgets; Background
task budgets.

When a budget cannot be respected, provide structured diagnostics. Do not
silently drop required semantic outputs.

### 37. Large image and mask optimization

Investigate: Tiled processing; Tiled display resources; Changed-region
updates; Compact masks; Efficient label maps; Region-limited processing;
Sparse geometry; Avoiding redundant full-image copies.

Preserve algorithm-specific requirements. Do not tile operations incorrectly
when global context or neighborhood support is required.

## Part VII — Execution planning

### 38. Dependency-aware execution plan

Create or improve an explicit reusable execution plan.

Analyze: Data dependencies; Control dependencies; Resource dependencies;
Function dependencies; State dependencies; Effect ordering; Type
compatibility; Conditional execution.

Do not change workflow semantics merely to simplify scheduling.

### 39. Plan preparation and reuse

Separate appropriate preparation from repeated execution.

Examples: Type validation; Dependency analysis; Node preparation; Model
session preparation; Pattern preparation; Calibration-map preparation; Static
parameter processing.

Reuse prepared information only when compatible. Define exact invalidation
rules. Do not reuse a plan after a semantic change that invalidates it.

### 40. Required-output execution

Investigate dependency-limited execution.

Examples: Execute only operations required for a selected output; Execute up
to a selected node; Execute a selected inspection region; Evaluate a selected
reusable function.

Preserve explicit side-effect semantics. Do not skip operations whose effects
are required by the execution contract. Diagnostic-only differences must not
change required business outcomes.

### 41. Constant and invariant computation

Investigate: Constant folding; Static parameter preparation; Loop-invariant
computation; Reusable resource preparation.

Only optimize operations where purity and dependency contracts justify it. Do
not move stateful or effectful operations across execution boundaries.

### 42. Prepare M10

Keep execution plans suitable for later standalone runtime packaging.

Prepare reusable contracts for: Validated plans; Resource requirements;
Backend requirements; Extension requirements; Execution policies.

Do not implement the complete standalone production runtime during M9.

## Part VIII — Safe parallel execution

### 43. Parallel execution model

Implement or improve dependency-safe parallel execution. Independent pure
operations should be eligible for concurrent execution where beneficial.

Examples: Independent inspection branches; Independent image transformations;
Independent component measurements; Independent model postprocessing
operations; Independent dataset samples.

Preserve correct output association and deterministic semantics.

### 44. Effect ordering

Respect existing effect contracts.

Do not parallelize operations whose relative order affects: State; File
writes; External resources; Network communication; Future camera triggers;
Future PLC commands; Future robot commands.

Unspecified or conflicting effects must be rejected or handled according to
documented policies.

### 45. Parallel loops

Investigate eligible parallel loop execution.

Examples: Inspect multiple independently located components; Process
independent images; Evaluate independent regions.

Preserve: Iteration identity; Result ordering; Failure semantics;
Cancellation; Resource limits.

Do not parallelize loops with unresolved cross-iteration state dependencies.

### 46. Nested parallelism

Avoid oversubscription across: Workflow scheduler; Dataset evaluation; OpenCV
internal threads; ONNX Runtime internal threads; Training workers;
Optimization experiments; Preview requests.

Use coherent resource policies. Do not create uncontrolled thread pools at
every layer.

### 47. Determinism

Verify parallel and sequential execution equivalence.

Distinguish: Exact deterministic equality; Floating-point tolerance; Expected
nondeterminism; External-effect ordering.

Preserve documented numerical tolerances. Do not claim bit-identical results
where backend operations are inherently nondeterministic.

### 48. Parallel cancellation and failure

Define: Cancellation propagation; Failure propagation; Partial-result
handling; Resource cleanup; Worker termination; Pending task cancellation.

Do not leave orphan operations. Do not convert cancelled executions into valid
business outcomes.

## Part IX — Incremental recomputation and caching

### 49. Incremental execution

Implement or improve dependency-aware incremental execution. When one
parameter changes, recompute only the operations affected by that change where
semantically valid.

Examples: Change a threshold without reloading an unchanged image; Change a
detection score threshold without repeating compatible inference; Change an
overlay style without recomputing inspection results; Change a caliper
parameter without retraining a pattern; Change an output expression without
repeating unrelated operations.

### 50. Cache eligibility

Define explicit cache eligibility.

Consider: Purity; Determinism; State; Side effects; External resource access;
Time dependence; Randomness; Backend behavior.

Do not cache effectful operations merely because inputs appear identical. Do
not assume all nodes are pure.

### 51. Cache identity

Cache keys must incorporate relevant dependencies.

Include appropriate: Node type and implementation version; Effective
parameters; Input identities and revisions; Resource checksums; Model
versions; Calibration versions; Backend; Device; Precision; Spatial frame;
Execution context; Relevant random seed.

Do not use display names or mutable paths as the sole cache identity.

### 52. Cache invalidation

Verify invalidation for: Changed input; Changed parameter; Changed expression;
Changed resource; Changed model; Changed calibration; Changed backend; Changed
device; Changed extension implementation; Changed function; Changed execution
policy.

Prevent stale results from being presented as current.

### 53. Cache retention

Support bounded retention.

Measure: Hit rate; Miss rate; Evictions; Retained bytes; Recalculation cost;
Memory pressure.

Avoid caching everything indiscriminately. Use evidence to select practical
retention policies.

### 54. Incremental diagnostics

Expose why an operation: Recomputed; Reused a cached result; Was skipped;
Became invalid; Required new preparation.

Prepare intuitive explanations for the M9.25 debugger and M9.5 assistant.

## Part X — Classical vision and AI execution optimization

### 55. Real-world bottlenecks

Profile existing expensive workflows.

In particular, investigate: Pattern localization; Multi-angle pattern
matching; Surface inspection; Full-resolution processing; Barcode and OCR
pipelines; AI preprocessing; Inference; Dense anomaly maps; Segmentation
postprocessing; Contour extraction; Hybrid inspection.

Use actual measured bottlenecks. Do not assume which operations dominate.

### 56. Pattern search optimization

Investigate appropriate: Prepared pattern reuse; Coarse-to-fine search;
Search-region restriction; Candidate pruning; Pyramid processing; Efficient
refinement.

Distinguish semantics-preserving improvements from changed search behavior.
Any change that can alter detection quality must be evaluated separately. Do
not improve latency by silently reducing required search coverage.

### 57. ROI-aware inspection

Investigate reducing unnecessary full-image processing.

Reuse: Located component geometry; Dynamic fixtures; Explicit ROIs; Calibrated
spatial relationships.

Preserve exact coordinate mapping. Measure whether reduced processing regions
actually improve complete workflow latency.

### 58. AI pipeline optimization

Investigate: Model session reuse; Efficient preprocessing; Image-to-tensor
conversion; Avoiding unnecessary tensor copies; Batch inference where
appropriate; Efficient decoding; Mask reconstruction; Score filtering;
Postprocessing reuse.

Preserve arbitrary named model interfaces. Do not hardcode optimization around
one model family.

### 59. Historical M6 deferrals

Reconcile M6 requirements assigned to M9.

Include: Stateful or deferred OpenCV operations; Standalone non-maximum
suppression; Region-growing capabilities where previously deferred; Compact
geometry representation; Relevant execution performance limitations.

Review exact historical acceptance documents. Do not assume every historical
deferral remains open. Complete requirements assigned to M9 or request
explicit approval for any remaining genuine blocker.

## Part XI — Automatic workflow parameter optimization

### 60. Objective

Enable engineers to optimize complete industrial inspection workflows
scientifically. Do not merely provide a generic parameter-search script.

Create a first-class optimization architecture integrated with: Typed workflow
parameters; Dataset versions; Evaluation studies; Validation gates; Robustness
experiments; Resource versions; Profiling; Experimental revisions.

### 61. Optimization study resources

Create persistent optimization-study resources.

Record: Stable identity; Base workflow revision; Dataset version; Development
partitions; Search space; Objectives; Constraints; Search algorithm; Random
seed; Trial budget; Time budget; Resource budget; Trial results; Selected
candidates; Provenance.

Do not modify the original workflow during search.

### 62. Searchable parameters

Allow appropriate parameter types.

Include: Integer; Floating point; Boolean; Enumeration; Categorical resource
selection; Numerical quantities with units.

Support: Minimum and maximum values; Discrete values; Logarithmic ranges;
Conditional parameters; Parameter dependencies; Fixed parameters.

Validate actual workflow compatibility. Do not treat every parameter as an
unrestricted floating-point value.

### 63. Search constraints

Support appropriate constraints.

Examples: Odd morphology kernel size; Minimum search radius smaller than
maximum search radius; Valid ROI dimensions; Maximum permitted inference
resolution; Compatible model and decoder; Valid calibration configuration.

Reject invalid candidates before expensive execution where possible. Do not
optimize through invalid workflow configurations.

### 64. Initial search algorithms

Implement or integrate suitable extensible methods.

Include: Exhaustive grid search; Random search; Coordinate or local search;
Bayesian optimization; Evolutionary or population-based search where
appropriate.

Prioritize actual verified optimization behavior over a large catalog of
algorithm names. Use appropriately licensed dependencies. Do not label a
heuristic random search as Bayesian optimization.

### 65. Optimization budgets

Support: Maximum trials; Maximum elapsed time; Maximum concurrent trials;
Memory budgets; Early stopping; Cancellation.

Record trials that fail, time out or become invalid. Do not remove failed
trials to make optimization results look better.

### 66. Reproducible trial execution

Each trial must identify: Exact effective workflow configuration; Base
revision; Resource versions; Dataset version; Evaluation partition; Hardware;
Seed; Result; Performance.

Do not overwrite earlier trial evidence. Support appropriate resuming of
incomplete studies without mixing incompatible configurations.

### 67. Reuse evaluation infrastructure

Use ov-eval as the authoritative evaluation layer where appropriate.

Reuse existing: Classification metrics; Detection metrics; Segmentation
metrics; Anomaly metrics; Measurement metrics; Non-binary outcome evaluation;
Statistical confidence; Validation gates.

Do not introduce inconsistent optimization-specific definitions of accuracy or
false acceptance.

### 68. Locked test protection

Optimization must never use locked final test data for candidate selection.
Use appropriate development and validation partitions. Enforce protection at
the application-service level. Do not rely exclusively on a frontend warning.
Final evaluation of an explicitly selected candidate must remain a separate
operation. If final test results influence further development, record that
fact.

## Part XII — Multi-objective optimization

### 69. Industrial objectives

Support appropriate optimization objectives.

Examples: Maximize defect recall; Minimize false acceptance; Minimize false
rejection; Maximize decision coverage; Minimize invalid executions; Maximize
segmentation quality; Minimize measurement bias; Minimize measurement
uncertainty; Minimize latency; Minimize memory; Minimize resource consumption;
Improve robustness.

Do not assume maximizing overall accuracy is sufficient.

### 70. Hard constraints

Support hard acceptance constraints.

Examples: False acceptance below a specified limit; Minimum defect recall;
Minimum decision coverage; Maximum invalid execution rate; Maximum p95
latency; Maximum memory; Maximum measurement error; Required robustness
conditions.

Distinguish an observed metric meeting a threshold from statistically
sufficient evidence that the requirement is satisfied. Reuse M8 confidence and
validation-gate semantics.

### 71. Business error costs

Support explicit cost-based objectives.

Examples: Escaped defect cost; False rejection cost; Manual review cost;
Reinspection cost; Processing cost.

For example: Total expected evaluation cost may combine observed false
acceptances, false rejections, abstentions and execution costs according to
explicitly supplied coefficients. Do not invent business costs. Do not assume
every industrial application has the same error priorities.

### 72. Abstention and coverage

Prevent optimization from exploiting non-binary outcomes. A candidate must not
achieve apparently excellent accuracy by returning Unknown or Manual Review
for most difficult samples.

Report: Coverage; Conditional accuracy; Unconditional correct-decision rate;
Invalid executions; False acceptance; False rejection; Review burden.

Allow coverage constraints and explicit abstention costs.

### 73. Pareto optimization

Support meaningful multi-objective candidate comparison. Identify nondominated
candidates where appropriate.

Examples: Accuracy versus latency; False acceptance versus false rejection;
Robustness versus processing time; Segmentation quality versus memory;
Decision coverage versus risk.

Provide Pareto-front data through shared services. Prepare interactive Pareto
exploration for M9.25. Do not silently collapse all objectives into arbitrary
weights.

### 74. Candidate selection

Allow explicit candidate selection based on: Hard constraints; Objective
values; Confidence intervals; Practical costs; Resource limitations; Failure
evidence.

Do not automatically modify the saved workflow. Do not automatically approve a
model. Do not automatically deploy an optimization result.

### 75. Statistical safeguards

Account for: Small evaluation samples; Repeated candidate comparisons;
Optimization overfitting; Correlated physical components; Grouped
acquisitions; Class imbalance; Measurement variability.

Do not claim that the best observed trial is necessarily the best production
configuration. Preserve uncertainty and evaluation limitations.

## Part XIII — Robustness optimization

### 76. Reuse M8 robustness infrastructure

Use existing annotation-aware transformations and robustness studies.

Support representative: Rotation; Translation; Scale; Brightness; Contrast;
Blur; Noise; Occlusion; Relevant perspective changes.

Preserve transformation provenance. Do not treat derived images as independent
physical acquisitions.

### 77. Robustness-aware objectives

Allow optimizing across multiple conditions.

Examples: Mean performance; Worst-condition performance; Performance
variation; Minimum defect recall across conditions; Maximum error under
specified illumination changes; Maximum measurement variation.

Clearly define how conditions are weighted. Do not hide a severe failure under
favorable average performance.

### 78. Candle illumination study

Investigate the M8.5 candle classification limitation. Use appropriate
existing images and controlled transformations.

Compare representative: Original model; Alternative preprocessing;
Illumination normalization; Classical features; Hybrid methods; Appropriate
threshold configurations.

Do not automatically claim synthetic brightness changes represent actual
factory illumination changes. Use independent real acquisitions when
available. Do not begin a large unrelated model-training milestone. Existing
training infrastructure may be reused for carefully controlled experiments.

### 79. PCB orientation confounding

Preserve the known VisA PCB orientation bias.

Evaluate appropriate: Orientation-only baseline; Orientation-stratified
results; Localization and alignment; Rotation-aware preprocessing;
Defect-region evidence; Classical and trained hybrid configurations.

Do not optimize a shortcut that predicts orientation instead of actual
defects. Do not claim the confounding problem is solved without suitable
independent evidence.

### 80. Failure-oriented optimization

Allow engineers to investigate performance across: Difficult orientations;
Small defects; Low contrast; Occlusion; Borderline defects; Missing
components; Difficult normal parts; Invalid measurements.

Use development partitions. Do not repeatedly tune against previously locked
final test failures.

## Part XIV — Advanced debugging foundations

### 81. Integrate the supplementary IDE specification

Read the authoritative M9.25 integrated engineering experience specification.
Implement the underlying execution and semantic foundations assigned to M9.
The complete professional visual debugger will be refined during M9.25. Do not
prematurely redesign the entire frontend.

### 82. Debug execution controls

Extend existing execution controls.

Support appropriate: Start; Pause at safe points; Continue; Step into; Step
over; Step out; Run to selected node; Breakpoints; Cancellation.

Define exact behavior under parallel execution. Do not claim immediate
interruption of a native operation that cannot be interrupted.

### 83. Conditional breakpoints and watches

Implement appropriate: Node breakpoints; Conditional breakpoints; Break on
invalid execution; Break on selected outcome; Loop-iteration breakpoints;
Read-only watch expressions.

Use the existing safe typed expression infrastructure. Do not permit arbitrary
shell execution. Bound watch evaluation.

### 84. Execution identity and navigation

Preserve: Run identity; Invocation identity; Function identity; Node identity;
Loop iteration; Component identity; Branch identity.

Provide efficient structured retrieval. Do not require loading enormous
complete traces to inspect one failed component.

### 85. Recorded execution evidence

Implement bounded recording policies.

Capture appropriate: Workflow revision; Effective configuration; Resource
identities; Execution events; Selected intermediate values; Selected
intermediate images; Diagnostics; Geometry; Errors; Timing.

Use configurable recording budgets. Preserve exact evidence provenance.

### 86. Historical replay

Support navigating recorded execution evidence without reexecuting the
workflow. Distinguish historical evidence replay from reverse execution. Do
not claim reconstruction of state that was not recorded. Never repeat external
side effects merely to inspect historical evidence. Prepare the future visual
debugger, failure navigation and AI-assisted diagnosis.

## Part XV — Engineering experimentation foundations

### 87. Isolated experiments

Implement shared services for isolated engineering experiments.

Support: Base workflow reference; Base revision; Temporary semantic changes;
Temporary parameter overrides; Effective configuration; Resource references;
Experiment execution; Experiment evidence; Comparison.

Reuse ordinary workflow semantics. Do not introduce a separate scratchpad
execution engine.

### 88. Original workflow integrity

The original saved workflow must remain unchanged during experimentation.

Use suitable: Copy-on-write configuration; Isolated working revisions; Shared
immutable resources; Explicit temporary outputs.

Do not duplicate all project resources unnecessarily.

### 89. Experiment promotion

Implement semantic promotion foundations.

Support: Difference calculation; Change preview; Base revision validation;
Conflict detection; Selective promotion where appropriate; Atomic semantic
application; Undo.

Require explicit promotion. Do not automatically adopt a successful
experiment.

### 90. Experiment effect policies

Define restrictive default policies for experiments.

Do not silently execute: File writes outside approved locations; Network
transmissions; Hardware commands; Future production effects.

Support recorded inputs and simulation where appropriate. Prepare M9.5
autonomous experimentation without granting unrestricted execution authority.

## Part XVI — Live preview execution

### 91. Shared preview contract

Implement or extend preview execution infrastructure.

Record: Preview identity; Workflow revision; Input identities; Selected node
or subgraph; Temporary parameters; Execution scope; Resolution; Resource
budget; Cancellation; Result provenance.

Use actual OpenVision execution services.

### 92. Preview levels

Support distinct execution levels: Visual-only local preview; Exact
selected-operation preview; Approximate reduced-resolution preview;
Incremental downstream preview; Full authoritative execution.

Clearly distinguish these levels. Do not present approximate previews as
validated inspection results.

### 93. Latest-request scheduling

Rapid parameter editing must not accumulate obsolete computations.

Support: Debouncing; Superseding requests; Cooperative cancellation;
Stale-result rejection; Bounded concurrency; Appropriate cache reuse.

The newest relevant preview should take priority over obsolete intermediate
requests.

### 94. AI and classical preview examples

Demonstrate representative: Threshold adjustment; Morphology adjustment;
Filter parameter adjustment; Pattern search configuration; Caliper search
configuration; Detection confidence filtering; Anomaly threshold filtering;
Segmentation threshold adjustment.

Reuse compatible raw inference outputs. Do not repeat inference merely because
a downstream score threshold changed.

### 95. Preview and measurement correctness

Preserve: Coordinate mappings; Physical units; Calibration validity;
Part-height semantics; Measurement uncertainty.

Do not silently approximate calibrated measurements through reduced-resolution
previews. Keep visual-only geometry manipulation independent of expensive
measurement execution.

## Part XVII — Background task coordination

### 96. Shared task architecture

Review existing job systems.

Unify or coordinate appropriate: Training jobs; Dataset operations; Evaluation
jobs; Optimization studies; Preview requests; Model preparation; Calibration
operations; Report generation.

Establish coherent task identities and lifecycle contracts. Do not create
competing progress systems.

### 97. Task lifecycle

Support explicit: Created; Queued; Preparing; Running; Waiting; Cancelling;
Cancelled; Completed; Failed; Interrupted; Paused where genuinely supported.

Distinguish cancellation requested from cancellation confirmed. Provide
structured failures and result references.

### 98. Resource scheduling

Implement appropriate: Concurrency limits; CPU budgets; Memory budgets;
Backend limits; Task priorities; Interactive request priority; Resource
contention policies.

Prevent background evaluation or training from unnecessarily starving
interactive editing. Do not promise hard real-time guarantees.

### 99. Task persistence and cleanup

Define actual behavior across: Workspace switching; Document closing;
Application shutdown; Worker failure; Application restart.

Prevent orphan workers. Preserve completed artifacts appropriately. Do not
claim continued execution after application exit unless actually implemented.

### 100. Task Center foundations

Expose shared task information through: Application services; CLI; MCP;
Existing desktop presentation where appropriate.

Prepare the professional Global Task Center for M9.25. Do not prematurely
create another large permanent panel.

## Part XVIII — Project and semantic comparison foundations

### 101. Project indexing

Implement or prepare efficient project-level indexing required by the M9.25
Project Explorer. Review existing resource architecture.

Support appropriate: Stable resource discovery; Resource categories;
Dependency references; Reverse references; Search; Missing-resource
diagnostics; Compatibility information.

Do not create a second authoritative resource registry.

### 102. Semantic comparison

Implement reusable comparison foundations for workflow revisions and
experiments.

Distinguish: Added nodes; Removed nodes; Changed connections; Changed
parameters; Changed expressions; Changed resource references; Changed function
definitions; Layout-only changes.

Use stable identities. Prepare visual semantic comparison for M9.25.

### 103. Change impact analysis

Provide structural dependency impact analysis.

Identify potentially affected: Nodes; Outputs; Functions; Workflows;
Resources; Evaluation studies.

Do not present structural impact analysis as proof of actual behavioral
impact. Offer controlled execution comparison where appropriate.

### 104. Preserve milestone boundaries

Full Project Explorer, graphical Git integration, docking, Learning Center and
cross-workspace drag-and-drop refinement belong primarily to M9.25. Implement
the shared technical foundations needed for those capabilities. Do not begin
the comprehensive visual redesign now.

## Part XIX — Frontend performance

### 105. Frontend profiling is mandatory

M9 must measure actual desktop interaction performance. Backend execution
latency alone is insufficient.

Inspect: Svelte reactive dependencies; Global state updates; Component
subscriptions; Svelte Flow rendering; Graph-wide rerendering; Image-viewer
rendering; Mask editing; Thumbnail loading; IPC; Layout recalculation;
Main-thread work; Resource decoding; Memory retention.

### 106. Interaction measurements

Measure representative: Pointer-to-render latency; Node dragging frame times;
Graph panning frame times; Graph zoom frame times; Image panning frame times;
Image zoom frame times; ROI manipulation; Mask painting; Panel resizing;
Workspace switching; Large dataset scrolling.

Record: p50; p95; p99 where meaningful; Dropped frames; Long main-thread
tasks; Memory.

Do not claim smoothness based solely on average FPS.

### 107. Separate transient and authoritative state

Prepare the interaction architecture required by M9.25. Transient visual
interactions should not require unnecessary Rust IPC round trips.

Examples: Dragging a node; Moving a wire; Resizing an ROI; Painting a mask;
Scrubbing a numerical parameter; Resizing a panel.

Use local transient previews where appropriate. Commit validated semantic
changes through shared services. One completed gesture should produce one
coherent transaction and one appropriate undo operation. Do not introduce
incompatible frontend-only workflow semantics.

### 108. Image and mask IPC

Investigate unnecessary transfers.

Avoid: Entire image serialization on every pointer event; Entire mask
transmission for small brush changes; Repeated transfer of unchanged
resources; Unnecessary JSON representations of large binary values.

Reuse existing binary and resource-handle mechanisms. Preserve bounded
lifetimes.

### 109. Graph scalability

Measure representative: 50-node graphs; 100-node graphs; 500-node graphs;
1,000-node graphs where practical.

Include connections and nested functions.

Investigate: Viewport culling; Efficient subscriptions; Stable node
identities; Reduced off-screen rendering; Efficient edge updates; Appropriate
graph virtualization.

Do not remove semantic information merely to obtain favorable benchmarks.

### 110. Proposed interaction performance targets

Establish documented hardware and realistic workload conditions.

Initial objectives: Immediate local visual acknowledgement; Approximately
one-frame feedback for ordinary direct manipulation; Approximately 60 FPS for
ordinary canvas interaction on a suitable 60 Hz reference display; Responsive
image navigation; Responsive mask editing; Bounded memory; No unnecessary
blocking during inference, evaluation or training.

Treat these as engineering objectives to measure and refine. Do not promise
universal performance across arbitrary machines.

### 111. Existing drag-and-drop problem

Preserve the current identified issue: The node tray uses ordinary browser
dragging without the intended professional drag preview or magnetic behavior,
and existing graphical tests do not cover the interaction.

During M9: Establish the interaction performance baseline; Identify technical
limitations; Prepare efficient transient interaction state; Establish
appropriate graphical test foundations.

During M9.25: Implement the mandatory premium tray-to-canvas drag-and-drop
interaction; Implement the full motion and interaction lifecycle; Perform
human usability review.

Do not substitute a superficial animation for the required redesign.

## Part XX — Extensibility and AI-native integration

### 112. Public extension contributions

Extend public contracts where appropriate.

Support contributions for: Profiling; Execution preparation; Cache
eligibility; Resource size reporting; Optimization search strategies;
Objective functions; Preview execution; Task reporting; Debugger metadata;
Resource comparison.

Keep built-in functionality aligned with public contracts. Do not require
modifying the central engine for every new optimizer.

### 113. Independent extension proof

Demonstrate meaningful independent contributions.

Examples: Custom optimization objective; Custom search strategy; Custom node
preparation metadata; Custom preview provider; Custom resource comparison.

Use public SDK interfaces. Verify actual execution. Do not claim dynamic
extension loading has been completed. That remains M11.

### 114. CLI

Expose significant M9 capabilities through CLI.

Include appropriate: Benchmark execution; Profile generation; Profile
inspection; Execution-plan inspection; Cache statistics; Optimization study
creation; Trial execution; Trial inspection; Pareto analysis; Experiment
creation; Temporary overrides; Experiment comparison; Recorded evidence
inspection; Preview execution; Task inspection.

Follow actual existing command conventions. Use structured outputs. Preserve
bounded result retrieval.

### 115. MCP

Expose appropriate capabilities through actual MCP tools. An external
engineering agent should be able to:

1. Inspect workflow performance.
2. Identify expensive nodes.
3. Inspect execution plans.
4. Query cache behavior.
5. Inspect dependency relationships.
6. Retrieve bounded execution evidence.
7. Create an isolated experiment.
8. Propose parameter overrides.
9. Request a bounded preview.
10. Define optimization objectives.
11. Configure an authorized optimization study.
12. Inspect trial results.
13. Compare candidate configurations.
14. Inspect robustness results.
15. Analyze Pareto candidates.
16. Monitor task states.
17. Request permitted cancellation.
18. Propose experiment promotion.

Do not grant unrestricted execution authority.

Preserve permissions for: Resource-intensive operations; Data transfer; Paid
compute; Hardware access; Model approval; Semantic promotion; Production
changes.

### 116. Prepare M9.5

M9 should make it possible for the future assistant to perform evidence-based
engineering.

The assistant should eventually be able to: Diagnose a bottleneck; Inspect
failing samples; Understand actual execution traces; Create isolated
experiments; Compare alternative algorithms; Tune parameters under
constraints; Analyze robustness; Explain trade-offs; Propose validated
improvements.

Do not implement the full embedded assistant during M9. Do not introduce
mandatory LLM dependencies.

## Part XXI — Real-world demonstrations

### 117. Demonstration A — Performance regression baseline

Benchmark representative existing workflows before and after
semantics-preserving optimization. Verify equivalent results.

Report: Latency; Throughput; Memory; Allocation behavior; Copies; Cache
behavior; Diagnostic overhead.

Do not select only favorable examples. Include regressions and unresolved
bottlenecks.

### 118. Demonstration B — Trained hybrid PCB inspection

Investigate the reported approximately 375 ms hybrid inspection. Measure
actual bottlenecks.

Separate: Localization; Alignment; Preprocessing; Inference; Postprocessing;
Classical region analysis; Decision logic; Diagnostics.

Apply justified optimizations. Preserve original accuracy and outcome
semantics for semantics-preserving comparisons. Do not promise an arbitrary
speedup.

### 119. Demonstration C — Parallel component inspection

Use a representative multi-component inspection.

Compare: Sequential execution; Parallel execution; Different resource budgets.

Verify: Component identity; Result ordering; Numerical equivalence; Failure
behavior; Cancellation; Latency; Throughput; Memory.

### 120. Demonstration D — Incremental recomputation

Demonstrate:

1. Execute an inspection.
2. Change a downstream threshold.
3. Inspect reused intermediate results.
4. Inspect recomputed operations.
5. Compare against complete fresh execution.
6. Verify equivalent final results.
7. Change a model or calibration.
8. Verify necessary cache invalidation.

### 121. Demonstration E — Automatic parameter optimization

Use a real industrial inspection development dataset.

Define: Searchable parameters; Search space; Objectives; Hard constraints;
Trial budget.

Compare representative search methods. Preserve original configuration. Select
a candidate explicitly. Evaluate it independently where unused evaluation data
exists.

### 122. Demonstration F — Multi-objective optimization

Demonstrate optimization across: False acceptance; False rejection; Decision
coverage; Latency; Memory.

Include Pareto candidates. Show that different business priorities can
legitimately select different configurations. Do not automatically declare the
highest-accuracy candidate best.

### 123. Demonstration G — Robustness

Investigate the candle lighting limitation and PCB orientation confounding.
Compare appropriate development configurations.

Report: Original performance; Condition-specific performance; Worst-condition
performance; Failure cases; Latency; Remaining limitations.

Do not claim production robustness from synthetic transformations alone.

### 124. Demonstration H — Debugging and isolated experimentation

Use an actual failed sample.

Demonstrate: Retrieve execution evidence; Inspect nested operations; Identify
a failing operation; Create an isolated experiment; Adjust parameters; Compare
results; Promote an explicitly selected change.

Verify that the original workflow remained unchanged before promotion.

### 125. Demonstration I — Live previews

Demonstrate rapid parameter adjustments.

Verify: Immediate local visual feedback; Bounded computation; Cancellation of
obsolete previews; Correct final preview identity; Accurate full execution;
Cache reuse where valid.

Measure actual latency.

### 126. Demonstration J — Concurrent background operations

Execute representative background evaluation or training.

While the task runs, verify: Graph navigation; Image navigation; Dataset
browsing; Ordinary parameter editing; Preview requests; Task cancellation.

Use graphical CI for actual desktop interaction. Measure responsiveness.

## Part XXII — Implementation sequence

### 127. Recommended implementation increments

**M9-A — Baseline and architecture review**

Existing implementation review; Benchmark methodology; Reproducible
performance baselines; Historical deferrals; M9.25 technical dependencies.

**M9-B — Profiling infrastructure**

Execution timings; Invocation identities; Timeline; Memory; Copies;
Critical-path analysis.

**M9-C — Compact values and resource optimization**

Geometry; Typed collections; Immutable sharing; ROI views; Buffer reuse;
Resource lifetimes.

**M9-D — Execution planning**

Dependency analysis; Plan preparation; Plan reuse; Required-output execution.

**M9-E — Safe parallel execution**

Independent operations; Independent loops; Resource coordination;
Deterministic results; Effect safety.

**M9-F — Incremental execution**

Cache eligibility; Cache identity; Invalidation; Bounded retention;
Incremental diagnostics.

**M9-G — Classical and AI optimization**

Real bottlenecks; Pattern search; ROI processing; Preprocessing; Inference;
Postprocessing.

**M9-H — Optimization architecture**

Study resources; Search spaces; Objectives; Constraints; Trial execution;
Search algorithms.

**M9-I — Multi-objective and robustness**

Pareto candidates; Error costs; Coverage; Statistical safeguards; Robustness
studies.

**M9-J — Debugger foundations**

Execution controls; Breakpoints; Watches; Recorded evidence; Historical
replay.

**M9-K — Experiments and previews**

Isolated revisions; Temporary overrides; Semantic differences; Promotion;
Preview scheduling.

**M9-L — Background task coordination**

Task contracts; Resource budgets; Cancellation; Cleanup; Shared reporting.

**M9-M — Project and semantic comparison foundations**

Project indexing; Resource dependencies; Structural comparison; Impact
analysis.

**M9-N — Frontend performance**

Reactive state; Rendering; IPC; Graph scaling; Viewer performance; Interaction
measurements.

**M9-O — CLI, MCP and extensions**

Public contracts; Independent contributions; Actual protocol verification.

**M9-P — Demonstrations and final acceptance**

Real-world benchmarks; Scientific validation; Regression; Documentation;
Acceptance review.

Adjust implementation order according to actual dependencies. Run focused
verification after each coherent increment.

## Part XXIII — Mandatory acceptance checklist

### 128. Track 150 acceptance criteria individually

Create a dedicated M9 acceptance review.

#### Performance baseline and profiling

1. Reproducible performance methodology exists.
2. Baseline hardware and software are documented.
3. Cold and warm execution are measured.
4. Representative real-world workloads are benchmarked.
5. Per-node timing is available.
6. Nested invocation timing is available.
7. Loop profiling is available.
8. Parallel execution timelines are supported.
9. Preparation and execution timings are distinguished.
10. Critical-path analysis is implemented appropriately.
11. Memory profiling is available.
12. Copy and transfer profiling is available.
13. Diagnostic overhead is measured.
14. Benchmark histories persist.
15. Incompatible benchmark comparisons produce warnings.

#### Compact values and resources

16. ADR 0039 is explicitly addressed.
17. Compact geometry representations are benchmarked.
18. Public geometry semantics are preserved.
19. Large point collections are optimized.
20. Large contour collections are optimized.
21. Relevant typed collections are optimized.
22. Numerical precision is preserved.
23. ADR 0061 area semantics remain unchanged.
24. Immutable image sharing is verified.
25. Immutable tensor sharing is verified.
26. Appropriate ROI views are supported.
27. Necessary materialization is explicit.
28. Buffer reuse is safe.
29. Resource ownership is verified.
30. Shared memory is not double-counted misleadingly.
31. Resource retention policies are explicit.
32. Cache memory is bounded.
33. Diagnostic memory is bounded.
34. Large image and mask processing are measured.
35. Resource lifetime regressions are tested.

#### Execution planning and parallelism

36. Dependency-aware execution planning exists.
37. Plan preparation is reusable.
38. Plan invalidation is correct.
39. Required-output execution is supported where valid.
40. Pure invariant preparation is reused safely.
41. Independent graph operations can execute concurrently.
42. Eligible independent loop iterations can execute concurrently.
43. Result ordering remains correct.
44. Explicit effects retain required ordering.
45. Stateful operations are handled correctly.
46. Parallel and sequential results are compared.
47. Numerical equivalence requirements are documented.
48. Nested parallelism is bounded.
49. Resource oversubscription is addressed.
50. Parallel failure propagation works.
51. Parallel cancellation works.
52. Parallel resource cleanup is verified.

#### Incremental execution

53. Incremental dependency analysis works.
54. Cache eligibility is explicit.
55. Cache identity includes effective configuration.
56. Resource-version identity is included.
57. Model and calibration changes invalidate appropriate results.
58. Backend and device changes invalidate appropriate results.
59. Function changes invalidate appropriate results.
60. Stateful operations are not cached incorrectly.
61. Incremental execution agrees with fresh execution.
62. Cache retention is bounded.
63. Cache statistics are available.
64. Recompute reasons are inspectable.
65. Stale results are prevented.

#### Vision pipeline optimization

66. Real-world pattern-search bottlenecks are investigated.
67. ROI-aware processing is verified.
68. Image preprocessing overhead is measured.
69. Inference preparation and session reuse are verified.
70. Postprocessing overhead is measured.
71. Compatible inference outputs can be reused.
72. Historical M6 deferrals assigned to M9 are reconciled.
73. Trained hybrid inspection performance is evaluated.
74. Semantics-preserving and accuracy-changing improvements remain distinct.
75. Actual before-and-after evidence is documented.

#### Automatic optimization

76. Persistent optimization studies exist.
77. Exact workflow revisions are recorded.
78. Exact dataset versions are recorded.
79. Typed search spaces are supported.
80. Conditional parameters are supported.
81. Search constraints are validated.
82. Grid search is verified.
83. Random search is verified.
84. Representative local search is verified.
85. Genuine Bayesian optimization is verified.
86. Representative population-based optimization is verified.
87. Search seeds and methodology are recorded.
88. Trial budgets are enforced.
89. Time budgets are enforced.
90. Trial cancellation works.
91. Invalid and failed trials are retained.
92. Trial results are reproducible within documented limitations.
93. Optimization reuses ov-eval.
94. Locked final test data is protected.
95. Original workflows remain unchanged during search.

#### Multi-objective and robustness

96. Multiple objectives are supported.
97. Hard constraints are supported.
98. False acceptance can be optimized.
99. False rejection can be optimized.
100. Decision coverage can be constrained.
101. Invalid executions are included appropriately.
102. Explicit business error costs are supported.
103. Pareto candidates are calculated correctly.
104. Candidate selection remains explicit.
105. Statistical confidence is considered.
106. Robustness transformations reuse existing M8 contracts.
107. Worst-condition performance is measurable.
108. Candle illumination robustness is investigated.
109. PCB orientation confounding remains explicitly evaluated.
110. Final candidate evaluation remains separate from development.

#### Debugger, experiments and previews

111. Debug execution controls are coherent.
112. Breakpoints and supported conditional breakpoints work.
113. Watch expressions are safe and bounded.
114. Nested execution identities remain inspectable.
115. Recorded execution evidence is bounded.
116. Historical replay does not repeat external effects.
117. Isolated engineering experiments exist.
118. Temporary overrides are explicit.
119. Original workflows remain unchanged during experimentation.
120. Experiment semantic comparison works.
121. Promotion detects revision conflicts.
122. Promotion is explicit and transactional.
123. Preview execution contracts are reusable.
124. Exact and approximate preview modes are distinguishable.
125. Incremental previews preserve semantics.
126. Obsolete previews are cancelled or safely ignored.
127. Preview concurrency is bounded.
128. Preview latency is measured.

#### Tasks, projects and frontend performance

129. Shared background task lifecycle exists.
130. Task cancellation semantics are truthful.
131. Task scheduling respects resource budgets.
132. Background task cleanup is verified.
133. Project resource indexing foundations exist.
134. Resource dependency foundations exist.
135. Semantic workflow comparison distinguishes layout changes.
136. Frontend reactive-state bottlenecks are investigated.
137. Graph frame-time distributions are measured.
138. Image-viewer frame-time distributions are measured.
139. Pointer-to-render latency is measured.
140. Large graph performance is measured.
141. Large dataset and mask interaction performance are measured.
142. Responsiveness during background computation is verified.

#### Integration and final verification

143. Public extension contributions are verified.
144. CLI operations are verified.
145. Actual MCP protocol verification passes.
146. Representative real-world demonstrations are completed.
147. Historical limitations and independent verification status are accurately
   recorded.
148. M9.25 technical prerequisites are explicitly reconciled.
149. Required final regression and CI pass on the actual final commit.
150. Documentation, acceptance review, roadmap, handoff and remote branch are
   current.

For every criterion record: Status; Actual implementation; Relevant files;
Test evidence; Numerical evidence; Performance evidence; Platform
verification; Remaining limitations; Proposed deferral where necessary.

Do not count interfaces, mock implementations, constructed evidence or
unexecuted tests as completed functionality.

## Part XXIV — Verification requirements

### 129. Semantic equivalence

Create strong regression verification for semantics-preserving optimization.

Compare appropriate: Original and optimized execution; Sequential and parallel
execution; Fresh and cached execution; Complete and incremental execution;
Different diagnostic levels; Compact and previous value representations.

Verify: Exact outcomes; Typed output identity; Relevant numerical values;
Geometry; Coordinate mappings; Measurement uncertainty; Calibration behavior;
Effect ordering; Error behavior.

Do not weaken tolerances merely to accommodate incorrect optimization.

### 130. Optimization algorithm verification

Verify optimization methods using appropriate: Analytically known objectives;
Deterministic numerical fixtures; Constrained problems; Mixed discrete and
continuous parameters; Multi-objective reference cases; Invalid candidate
cases; Budget and cancellation cases.

Verify Pareto dominance calculations independently. Then demonstrate actual
industrial workflow optimization. Do not rely exclusively on synthetic
mathematical functions.

### 131. Failure and concurrency verification

Test representative: Cache invalidation races; Concurrent resource
preparation; Cancellation; Worker failure; Resource exhaustion; Stale
previews; Conflicting revisions; Invalid optimization candidates; Interrupted
experiments; Recorded resource eviction.

Ensure no incorrect valid business outcome is produced after execution
failure.

### 132. Desktop automation restriction

Preserve the explicit instruction: Do not drive or automate the desktop
application locally.

Use: Frontend component tests; Headless application services; CLI; MCP;
Existing graphical CI; Manual human review where available.

Do not bypass this restriction through another local desktop automation
mechanism. Use graphical CI to collect interaction measurements and actual
recordings where practical. Distinguish CI hardware performance from
representative physical desktop hardware performance.

### 133. Actual graphical CI

Add or extend representative scenarios for: Profiling; Cache inspection;
Optimization study configuration; Trial monitoring; Candidate comparison;
Temporary parameter overrides; Debugger controls; Preview requests; Background
task inspection; Graph interaction under computation; Image navigation under
computation.

Verify actual semantic results. Preserve the mandatory CI scenario inventory
check.

### 134. Final regression suite

Run all applicable: Formatting; Clippy; Core Rust tests; OpenCV tests; ONNX
tests; Combined backend tests; Calibration tests; Dataset tests; Annotation
tests; Evaluation tests; Measurement studies; Python training tests; Actual
training integration tests; Optimization tests; Parallelism tests; Cache
tests; Resource lifetime tests; Debugger tests; Preview tests; Task tests;
Frontend tests; Type checking; Frontend builds; Generated bindings; Existing
example suites; New M9 examples; Real-world showcase; CLI verification; Actual
MCP protocol verification; Actual desktop graphical CI; Relevant benchmarks.

Do not remove existing scenarios. Do not count a scenario file as executed
merely because it exists. Verify the actual final commit.

## Part XXV — M9.25 and future milestone boundaries

### 135. Prepare the UI/UX redesign

Preserve both authoritative M9.25 specifications: 150 product experience
acceptance criteria; 120 supplementary IDE acceptance criteria.

Reconcile technical dependencies.

Provide foundations for: Responsive graph interaction; Premium node drag and
drop; Contextual properties; Live previews; Visual debugging; Scratchpads;
Project Explorer; Semantic visual diffs; Global Task Center; Cross-workspace
resource operations.

Do not implement the entire redesigned workbench during M9. Do not create
additional unnecessary permanent panels. Use existing shared components.

### 136. Preserve permanent UI principles

All newly introduced M9 interfaces must respect: Progressive disclosure;
Contextual presentation; Minimal visual clutter; Immediate feedback;
Non-blocking execution; Clear cancellation; Truthful progress; One coherent
undo per gesture; Consistent shared components.

Do not postpone every usability consideration until M9.25.

### 137. Prepare M9.5

Preserve shared programmatic contracts for evidence-based AI engineering.

The future assistant must be able to reuse actual: Profiling; Dependency
analysis; Debugger evidence; Experiment infrastructure; Optimization; Preview
execution; Task coordination.

Do not implement a second private engineering engine for the assistant.

### 138. Preserve later milestones

Maintain compatibility with: M10 standalone runtime; M11 dynamic extensions
and reusable libraries; M12 cameras and physical validation; M13 PLC and
robots; M14 recipes; M15 operator HMI; M16 production deployment; M17 GPU and
advanced hardware acceleration; M18 3D vision.

Do not implement advanced GPU-resident execution architecture prematurely
unless required by an existing verified dependency. Preserve the approved
actual GPU training verification deadline. Preserve the M7 physical validation
deadline.

## Part XXVI — Documentation and final report

### 139. Documentation

Create or update appropriate: M9 specification; Performance methodology;
Profiling architecture; Execution planning; Parallel execution; Effect
ordering; Compact value representation; Memory management; ROI views; Resource
lifetimes; Incremental execution; Cache contracts; Optimization architecture;
Search methods; Objective definitions; Constraint semantics; Pareto analysis;
Robustness optimization; Debugger architecture; Recorded execution; Experiment
isolation; Promotion; Preview execution; Task scheduling; Project indexing;
Semantic comparison; Frontend performance; Public SDK; CLI; MCP; Relevant
ADRs; Benchmark results; Acceptance review; Roadmap; Handoff.

Avoid conflicting authoritative documents.

### 140. Independent showcase coordination

Where the independent showcase session is available, request application-level
verification.

Suggested exercises: Profile an existing inspection; Compare sequential and
parallel execution; Investigate a performance bottleneck; Optimize a real
inspection under constraints; Analyze robustness; Debug a failed sample;
Create an isolated experiment; Verify incremental execution; Assess live
preview behavior.

Preserve independent worktrees. Do not claim an independent assessment
occurred without actual evidence.

### 141. Final M9 report

Provide an evidence-based report containing:

1. Baseline measurements.
2. Profiling capabilities.
3. Critical bottlenecks.
4. Compact geometry results.
5. Memory improvements.
6. Allocation improvements.
7. Copy and transfer improvements.
8. Execution planning.
9. Parallel execution.
10. Incremental execution.
11. Cache performance.
12. Pattern-search performance.
13. Classical vision performance.
14. AI inference performance.
15. Hybrid inspection performance.
16. Numerical equivalence evidence.
17. Optimization algorithms.
18. Optimization study architecture.
19. Actual industrial optimization results.
20. Multi-objective results.
21. Pareto candidate examples.
22. Decision coverage and error trade-offs.
23. Statistical safeguards.
24. Robustness results.
25. Candle illumination findings.
26. PCB orientation findings.
27. Debugger capabilities.
28. Recorded execution capabilities.
29. Experiment isolation.
30. Experiment promotion.
31. Preview correctness.
32. Preview performance.
33. Task coordination.
34. Background operation responsiveness.
35. Project and comparison foundations.
36. Graph interaction frame times.
37. Image-viewer frame times.
38. Pointer-to-render latency.
39. Large dataset performance.
40. Peak memory.
41. Independent extension verification.
42. CLI verification.
43. MCP verification.
44. Actual graphical CI.
45. Independent showcase status.
46. Historical deferral reconciliation.
47. All 150 acceptance statuses.
48. Remaining limitations.
49. Proposed deferrals.
50. Final CI and repository state.
51. Readiness for M9.25.

Include before-and-after benchmark tables. Report both improvements and
regressions. Do not report speculative speedups as achieved results.

### 142. M9.25 handoff

At the end of M9, provide a dedicated handoff for M9.25.

Include: Existing frontend architecture; Actual performance bottlenecks
resolved; Remaining frontend limitations; Transient interaction state
architecture; Preview services; Debugger services; Task services; Experiment
services; Project indexing; Semantic comparison; Resource operations;
Graphical test infrastructure; Existing 19-point usability issue inventory;
Interaction catalogue; Complete 150-criterion UI/UX specification; Complete
120-criterion IDE specification.

Identify which technical prerequisites are complete and which remain. Do not
claim the redesign is already completed.

## Part XXVII — Working instructions

### 143. Git and implementation discipline

Continue autonomously through ordinary implementation decisions. Use dedicated
feature branches. Maintain the draft pull request. Commit and push coherent
verified increments. Verify remote synchronization. Keep documentation
current.

Do not: Push directly to main; Force-push; Delete branches without
authorization; Overwrite independent worktrees; Commit credentials; Commit
private industrial datasets; Commit unnecessary large model artifacts; Commit
benchmark caches; Commit recorded execution caches; Commit unnecessary
generated artifacts.

Do not install substantial system-wide dependencies without authorization. Do
not start paid compute. Do not operate external industrial hardware without
authorization. Do not silently waive acceptance requirements.

### 144. Stop conditions

Only stop for: Genuine external blockers requiring intervention; Significant
architectural decisions requiring explicit approval; Required deferrals
requiring approval; Final milestone acceptance.

Continue independent work where practical. Do not repeatedly ask permission
for ordinary engineering decisions. Do not merge M9 without authorization. Do
not begin M9.25 before M9 acceptance.

### 145. Begin now

Start with:

1. Verify final M8.5 CI on `43f966e` or the actual subsequent final commit.
2. Record the explicitly approved GPU verification deferral.
3. Reconcile all M8.5 criteria and historical deferrals.
4. Complete the authorized M8.5 merge.
5. Synchronize with main.
6. Establish the dedicated M9 feature branch and draft PR.
7. Read the complete M9.25 specifications.
8. Establish the authoritative M9 specification.
9. Establish reproducible performance baselines.
10. Implement professional profiling.
11. Address compact geometry and resource overhead.
12. Improve execution planning.
13. Implement dependency-safe parallel execution.
14. Implement incremental recomputation and bounded caching.
15. Optimize actual classical and AI pipeline bottlenecks.
16. Implement scientific automatic parameter optimization.
17. Implement multi-objective optimization.
18. Implement robustness-aware optimization.
19. Establish advanced debugger foundations.
20. Establish isolated experiment infrastructure.
21. Establish live preview execution.
22. Establish background task coordination.
23. Establish project indexing and semantic comparison foundations.
24. Optimize and measure frontend interaction performance.
25. Complete public extension, CLI and MCP integration.
26. Complete real-world demonstrations.
27. Complete final verification.
28. Produce the M9 acceptance review and M9.25 handoff.

The objective is not simply to make OpenVision execute faster. The objective
is to create a high-performance industrial engineering environment that can
understand its own execution behavior, identify bottlenecks, reuse resources
intelligently, execute independent work safely, investigate failures, perform
controlled experiments and optimize inspection configurations against
meaningful scientific and industrial requirements. M9 must make OpenVision
technically capable of delivering the exceptional responsive interaction
experience defined for M9.25. M9 must also provide the engineering
intelligence and experimentation infrastructure required by M9.5. Begin now
with the authorized M8.5 final acceptance procedure, then continue directly
into M9.

## Design direction

By the implementer. It becomes binding with the ADRs it names.

**One execution, four questions.** Everything in M9 answers one of these with
the same engine: what must run (plan), what can run at the same time
(scheduler), what is already known (cache), and what it cost (profile). There is
one `Executor`. A preview, an experiment, a trial of an optimisation, a debugged
run and a production run differ only in `RunOptions`.

1. **Plan (ADR 0073).** `Plan` already is the lowered, dependency-ordered form.
   It becomes inspectable (`Plan::describe`): steps, what each waits for, which
   may run together, effect order, cache eligibility with its reason, bodies of
   structured operations, what it needs from its host. A *target* (nodes or
   outputs) restricts a run to what they depend on. A restricted run says so in
   its report and is never an inspection result.
2. **Threads (ADR 0074).** One budget of threads per process in `ov-core`. The
   scheduler, loops, dataset evaluation, matchers and backends lease from it and
   take fewer when there are fewer, so no layer makes a pool of its own.
   Independent steps run on leased threads; a step with effects runs after the
   one before it in plan order, whatever else is free. Reports keep the order of
   the plan. An iteration of `for_each` may run beside others when its body has
   no state, no effects and carries nothing.
3. **Cache (ADR 0075).** A step's key is made of what it is (type, version,
   extension version, resolved types), what it is given and the level of
   diagnostics. A value that came out of a step is known by that step's key, not
   by reading its pixels; constants and inputs by content. Files are no part of a
   key: what a node resolved through the context is written down with the entry
   and compared before it is used again. Only a node that is deterministic or
   only reads files through the context is kept; state and effects never. The
   cache is bounded by bytes, belongs to its host and says for every step why it
   was run or reused.
4. **Profile (ADR 0076).** Reports carry when a step could start, when it did,
   when it ended and on which thread. The profile is derived from report and
   plan: cost per node and function over all invocations, timeline, critical path
   in theory and as observed. Copies are counted where `ov-core` makes them. What
   cannot be measured is absent with its reason.
5. **Values (amends ADR 0039).** Public types stay. Lists of numbers and lists of
   structures get packed storage behind `ListValue`; images may share a buffer at
   an offset, so that a crop is a view. Every change is measured against the
   previous commit and compared value for value.
6. **Optimisation (ADR 0077, `ov-optimize`).** A study names a frozen dataset
   version, a workflow by its hash, typed parameters, constraints as expressions,
   objectives as metrics of `ov-eval`. A trial is an ordinary study of `ov-eval`
   with other constants. Strategies and objectives are contracts of `ov-core`;
   the built-in ones use them. A locked partition is refused by the service. The
   last evaluation is a separate operation that records how often it was done.
7. **Experiments, previews, recordings, tasks (ADR 0078 to 0080).** An experiment
   is a base (path, hash) and a list of `EditCommand`s; promoting it is
   `apply_patch` on that base. A preview is a run with a target, overrides, the
   session's cache and effects refused; the newest one wins. A recording is a
   bounded file made from report and values; looking at it runs nothing. All long
   work reports through one task registry.
8. **Index and comparison.** Derived from files, never written beside them as a
   second truth.

**Order.** Baseline, profile, plan and threads, cache, values, then pipelines with
the profile as guide; optimisation after the cache, because trials profit from it;
debugger, experiments and previews after the plan; tasks, index, interface last.

**What proves it.** Every optimisation that must not change a result runs the
example suites four ways (one thread and several, with and without cache, old
binary and new) and compares every output. Timings come from release builds on an
idle machine, interleaved with the binary of the commit before, raw numbers kept.
