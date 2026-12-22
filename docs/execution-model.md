# Execution model

## Implemented

### Graph

A workflow is a set of **node instances**. Each instance references a **node
definition** by `NodeTypeId` and binds each of the definition's input ports to
exactly one source ([ADR 0003](adr/0003-input-bindings.md)):

| Binding | JSON | Meaning |
| --- | --- | --- |
| constant | `{"const": 128}` | literal stored in the workflow |
| connection | `{"connection": {"node": "a", "port": "out"}}` | another node's output |
| workflow input | `{"input": "threshold"}` | declared public input |
| *(absent)* | | the definition's default; an error if there is none |

Connections must form a DAG. Loops and feedback will be explicit constructs,
never arbitrary cycles.

A node may instead **call a subgraph** — a named graph with a typed
interface stored in the same workflow — and may name nodes it must run
`after`. See [subgraphs.md](subgraphs.md) for both, for nested execution,
error paths and execution budgets. Nodes that choose which subgraph runs
(`if`, `match`) or runs one repeatedly (`for_each`, `repeat`) are described
in [control-flow.md](control-flow.md); state variables, effects, resources,
cleanup and `try` in [state-and-effects.md](state-and-effects.md). A run
additionally reports `cleanup-failed` (warning, in
`ExecutionReport::diagnostics`) when a node could not release what it held.

A workflow declares **inputs** (id, type, optional default) and **published
outputs** (id, type, optional unit, source port). Everything else is private.

### Compilation

`compile(&Workflow, &Registry)` validates and lowers in one pass and reports
*all* problems it finds:

| Code | Severity | Meaning |
| --- | --- | --- |
| `unknown-node-type` | error | instance references an unregistered definition; when the workflow's `requires` names the extension, `missing.extension` says which |
| `extension-missing` | error | the node type comes from an extension (named in `requires`) that is not loaded; `missing` has the extension and the version recorded |
| `capability-unavailable` | error | a loaded extension declared the node type's capability unavailable here (e.g. a build without OpenCV); `missing` has the extension, the capability and the reason |
| `unknown-type` | error | workflow input/output uses an unregistered type |
| `unknown-input-port` | error | binding for a port the definition lacks |
| `missing-input` | error | required input left unbound |
| `unknown-source-node` | error | connection/output from a nonexistent node |
| `unknown-output-port` | error | connection/output from a nonexistent port |
| `unknown-workflow-input` | error | binding to an undeclared input (also: undeclared input supplied at run time) |
| `value-out-of-range` | error | a constant (or a default) of a number input lies outside the range its definition declares (`InputDefinition::range`); nodes report connected values out of range with the same code |
| `type-mismatch` | error | source type is not the target type and no implicit conversion exists; a constant that is not a literal of the port's type; a source whose shape cannot match a generic port (a float where `list<T>` is expected) |
| `dimension-mismatch` | error | a quantity is connected to, inferred with or compared against a quantity of another dimension (a length where an angle is expected); also in expressions |
| `invalid-type` | error | a type expression is malformed: wrong number of arguments, nested too deeply, a type variable outside a node definition |
| `type-conflict` | error | two inputs of a generic node require different types for the same parameter |
| `unresolved-type-parameter` | error | nothing determines a generic node's type parameter (not reported when the cause is an upstream error) |
| `constraint-not-satisfied` | error | the type chosen or inferred for a parameter lacks a required capability |
| `unknown-type-parameter` | error | the workflow gives an argument for a parameter the node does not declare |
| `cycle` | error | dependency cycle; names the nodes on it (also when the cycle passes through a variable) |
| `invalid-variable` | error | a variable declaration contradicts its scope (constant without value, execution variable without source, …) |
| `unknown-variable` | error | a binding or variable source names an undeclared variable (also: undeclared variable supplied at run time) |
| `variable-cycle` | error | variables are defined in terms of each other; names them |
| `expression-syntax` | error | the text of an expression binding is not an expression |
| `expression-too-complex` | error | an expression exceeds the length or nesting limits |
| `unknown-function` | error | an expression calls a function no extension registered |
| `unknown-field` | error | an expression reads or sets a field the structure does not have |
| `untyped-expression` | error | `none`, `#variant`, `{…}` or `[]` where nothing says which type is meant |
| `expression-evaluation` | error | an expression that reads only constants always fails (division by zero, overflow, …) |
| `unknown-subgraph` | error | a node calls a subgraph the workflow does not declare |
| `recursive-subgraph` | error | a subgraph runs itself, directly or through others; reported at every subgraph on the cycle |
| `branch-input-mismatch` | error | the branches of an `if` or `match` declare the same input (or the selector) with different types |
| `branch-output-mismatch` | error | the branches do not declare the same outputs, or an `if` without `else` runs a subgraph that has outputs |
| `invalid-try` | error | a `try` has `attempts` of 0, a body that asks for `error`, or an output named `recovered` |
| `ambiguous-state-access` | error | a write of a state variable is not ordered against another read or write of it |
| `state-read-before-write` | error | a state variable without an initial value is read where no write is ordered before |
| `not-writable` | error | a `set` names a variable that is not of scope `state` |
| `unordered-effects` | warning | two nodes with effects are not ordered against each other; they run in plan order |
| `invalid-loop` | error | a `for_each` or `repeat` uses the interface of its body inconsistently, or has a bound of 0 |
| `match-not-exhaustive` | error | a `match` without `default` does not cover every value of its type |
| `duplicate-case` | error | two cases of a `match` have the same value |
| `unknown-case` | error | a case of a `match` is not a value of the matched type |
| `unknown-predecessor` | error | `after` names a node that is not in the same graph |
| `node-version-mismatch` | warning | instance authored against another definition version |
| `missing-workflow-input` | error (run time) | no value and no default |
| `invalid-value` | error (run time) | a node output, supplied workflow input or supplied variable does not have the shape of its resolved type (wrong variant, element or field) |
| `missing-variable` | error (run time) | a configuration variable has no supplied value and no default |
| `variable-not-configurable` | error (run time) | a value was supplied for a constant or execution variable |
| `internal` | error | engine invariant violated (a bug) |

Each diagnostic carries a location (subgraph, node, port, interface id
and/or variable id; no subgraph means the workflow's own graph). Variables are described in [variables.md](variables.md).

A diagnostic about an expression is located at the port or variable the
expression belongs to and also carries a `span`, the byte range of the
affected text. The `unknown-…` and `type-mismatch` codes are used inside
expressions with the same meaning as for bindings. Expressions are parsed
and type-checked here, once per compilation; a run never parses
([expressions.md](expressions.md)). `ov_engine::describe_diagnostic` renders
a diagnostic with the line, column and text of its span.

Nodes are processed in dependency order, so that the types of a generic
node's inputs are known when its parameters are resolved
([type-system.md](type-system.md#generic-nodes-and-inference)). The result
also reports the concrete types of every node (`CompileResult::node_types`),
even when the workflow has errors elsewhere.

The resulting `Plan` lists steps in topological order. Ties are broken by node
id, so the order is a pure function of the workflow. Values are stored in
numbered slots; implicit conversions are recorded per input; constants are
converted once at compile time.

### Execution

`Executor::new(plan)` creates one `Node` object per step; they live as long as
the executor, so stateful nodes keep state across runs until
`Executor::reset()`.

`Executor::run(inputs, options)`:

1. Resolves workflow inputs (exact type required; defaults applied). Any
   problem → nothing executes, status `failed`.
2. Runs each step when everything it waits for is over: on the calling thread
   in plan order, or, where independent steps are worth it, on several threads
   ([ADR 0074](adr/0074-one-budget-of-threads.md)). The report, the values and
   the errors are those of the plan's order whatever the number of threads.
   `RunOptions::target` runs only the named nodes and what they need (an
   unknown name is the error `unknown-target`, and nothing runs);
   `RunOptions::effects` set to `refuse` leaves out every step with effects.
3. A node that returns an error is `failed`; every node depending on it is
   `skipped`; unrelated nodes still run.
4. After `execute`, the engine checks that the node set exactly its declared
   outputs with the declared types; violations fail the node (`internal`).
5. A node that panics is `failed` with kind `internal` and the message
   `the node panicked: …`; the instance is replaced by a fresh one, so state
   it had accumulated is lost. A panicking expression function fails the
   evaluation the same way. What is and is not contained:
   [ADR 0017](adr/0017-panic-containment.md).
6. Cancellation is checked before each node, nested ones included;
   long-running nodes may poll `ctx.is_cancelled()`.
7. Before each node the run's budget is checked (`RunOptions::budget`:
   call depth, number of executed nodes, duration). A node refused by it
   fails with kind `budget`; see [subgraphs.md](subgraphs.md#budgets).

Node error kinds: `invalid_input`, `io`, `processing`, `cancelled`,
`budget`, `internal`. An error raised inside a subgraph carries the path of
calls that led to it.

### Diagnostic levels

A run has a diagnostic level (ADR 0045): `off`, `summary` or `full`
(default). Nodes read it with `ExecContext::diagnostics()`; outputs marked
`diagnostic` in their definition are filled only at their level or above
and are otherwise empty (an empty list, an absent optional). Results never
depend on the level. Hosts set it through `RunOptions::diagnostics`,
`RunRequest::diagnostics`, `ov run --diagnostics` and the MCP run tools.
A diagnostic output that something reads (a connection, an expression, a
variable, a published output, also inside a subgraph) is always filled:
its node runs at that output's level at least. A debug run is at `full`.
`NodeReport::omitted_diagnostics` names the outputs left unfilled.

### Node error codes

The kind says how a failure is handled; a node may add a stable `code` that
says what it was (`NodeError::with_code`). Codes are kept through subgraph
calls, shown by the desktop and the CLI, and can be expected by a test case
(`error_code`). Codes in use:

| Code | Kind | Raised by | Meaning |
| --- | --- | --- | --- |
| `frame-mismatch` | invalid_input | geometry, transform, homography, image and fixture nodes; OpenCV warps (a transform not from the image's frame); merged channels and spectrum parts placed differently; session placements (`literal_overlays`, `move_handle`); OpenCV two-image nodes; `std.segment.blobs` (intensity image); OpenCV contour nodes (a polygon with vertices of several frames, a point not in the polygon's frame) | inputs are in different coordinate frames, or a shape is not in the frame a transform maps from, or two transforms do not chain, or two images combined pixel by pixel are placed differently in their frame |
| `format-mismatch` | invalid_input | OpenCV two-image nodes (`opencv.core.add`, `absolute_difference`, `bitwise_and` …) | the two images have different pixel formats; nothing is converted |
| `size-mismatch` | invalid_input | OpenCV two-image nodes, `std.segment.blobs` (intensity image), `opencv.core.merge_channels`, colour conversions to RGB, `opencv.core.inverse_dft` (spectrum parts, Like) | the two images have different sizes; nothing is resampled |
| `frame-unknown` | invalid_input | `std.frames.resolve` | the frame tree has no such frame |
| `frame-unreachable` | invalid_input | `std.frames.resolve` | the two frames have no common ancestor |
| `inconsistent-frames` | invalid_input | `std.transform.compose` | transforms lead from a frame back to itself without cancelling |
| `degenerate-transform` | invalid_input | `std.transform.from_points`, `std.affine2d.from_points`/`invert`, `std.homography.from_points`/`invert`/`compose`, `opencv.imgproc.warp_affine`/`warp_perspective` | the points define no direction, three points are collinear, or a transform collapses the plane (it has no inverse) |
| `not-a-similarity` | processing | `std.affine2d.to_transform` | the affine transform shears, scales x and y differently or mirrors beyond the tolerance |
| `outside-calibration` | processing | `std.mapping.*`, `std.image.warp` (per pixel: the mask), calibrated measurements | a position lies outside the region the calibration is valid for |
| `mapping-behind-camera` | processing | mappings | a position lies on or beyond the horizon of a projection |
| `mapping-singular` | processing | mappings | the mapping has no inverse there, or at all |
| `mapping-not-invertible` | processing | nonlinear mappings | the inversion gives no position (a distortion that folds, a negative radius) |
| `mapping-position-dependent` | invalid_input | `std.mapping.map_vector` | under perspective or distortion a free vector has no single image |
| `mapping-nonlinear` | invalid_input | `std.mapping.map_line` | the mapping bends straight lines |
| `mapping-mirrored` | invalid_input | `std.mapping.map_pose` | a pose has no image under a mirroring mapping |
| `remap-mismatch` | invalid_input | `std.image.remap` | the table was made for images of another size, frame or placement |
| `matrix-shape-mismatch`, `matrix-not-square`, `invalid-matrix` | invalid_input | `std.matrix.*` | the matrices do not fit the operation |
| `too-few-views`, `degenerate-geometry` | invalid_input | calibration estimators, `calib.measure.*` | fewer views than the method needs; the features or positions lie on a line or coincide |
| `estimation-did-not-start`, `estimation-did-not-converge`, `implausible-camera`, `too-many-outliers` | processing | calibration estimators | no first estimate, no minimum, a camera no lens has, or fewer inliers than needed: there is no calibration, never a filled-in one |
| `wrong-handedness`, `beyond-the-horizon`, `singular-mapping` | processing | `calib.planar.estimate`, loading a calibration | the plane is mirrored against what was stated; the plane's horizon crosses the observed region; a matrix without inverse |
| `invalid-observation`, `incompatible-observations` | invalid_input | calibration estimators | a view contradicts itself; views of different targets or image sizes |
| `incompatible-calibration` | invalid_input | calibration estimators and validation; (session) `measure_image` through a calibration | the calibration is for images of another size or frame |
| `validation-not-independent` | invalid_input | `calib.calibration.validate` | a view took part in the estimation it is to judge |
| `not-validated` | invalid_input | `calib.calibration.set_status` | a calibration is marked validated without a validation |
| `unsupported-camera-model`, `no-camera-model`, `no-measurement-plane` | invalid_input | `calib.*`, `opencv.calib3d.calibrate_camera` | the operation does not exist for the model; the calibration has no camera, or no plane to measure on |
| `plane-behind-camera` | invalid_input | `calib.calibration.at_height` | the stated height is beyond the camera |
| `marks-mismatch` | invalid_input | `calib.calibration.check_marks` | not as many marks as places |
| `distortion-not-invertible` | processing | calibrations with a lens model | the distortion folds at that position |
| `target-behind-camera`, `parallel-ray` | processing | `calib.pose.*`, `calib.camera.project`, `calib.ray.*` | no image, or no intersection, exists |
| `invalid-target`, `unsupported-target`, `target-not-drawable` | invalid_input | `calib.target.*`, `opencv.calib3d.find_*`, `opencv.objdetect.find_charuco` | the target contradicts itself; the detector does not know its kind; it cannot be drawn |
| `target-not-found`, `incomplete-target` | (status of an observation, not an error) | target detectors | the target was not seen, or not whole where identities need that |
| `invalid-view` | invalid_input | `calib.view.*` | a corrected image of no or an excessive size |
| `invalid-target-file`, `invalid-observations-file`, `invalid-calibration-file` | invalid_input | `calib.*.load` | the file is not one, or contradicts itself |
| `calibration-changed`, `calibration-invalidated`, `resource-pin-mismatch` | invalid_input | `calib.calibration.load` | the content does not match its checksum; a person withdrew it; it is not the version or content the workflow names |
| `not-physical` | invalid_input | `calib.measure.*` | the mapping leads to no plane with a unit |
| `feature-missing`, `propagation-failed`, `extrapolated` | (reason in a measurement record, not an error) | `calib.measure.*` | a feature was not found; the uncertainty could not be computed; positions outside the region were allowed |
| `invalid-uncertainty` | invalid_input | `calib.measure.*` | a stated uncertainty is not positive: unknown is none, not 0 |
| `no-limits`, `invalid-limits` | invalid_input | `calib.conform.*` | nothing to judge by; the lower limit is above the upper one |
| `within-limits`, `outside-limits`, `within-guard-band`, `uncertainty-unknown`, `uncertainty-incomplete` | (reason in a decision, not an error) | `calib.conform.*` | why the outcome is what it is |
| `singular-matrix`, `ill-conditioned`, `rank-deficient` | invalid_input | `std.matrix.inverse`/`solve`/`least_squares`, calibration estimators | there is no unique solution, or too few digits of it would be right |
| `not-symmetric`, `not-positive-definite` | invalid_input | `std.matrix.eigen_symmetric`, `std.matrix.cholesky` | the matrix is not of the kind the decomposition is for |
| `not-converged` | processing | iterative solvers | an iteration did not end |
| `non-finite` | invalid_input or processing | matrices, statistics, mappings | an input or a result is NaN or infinite |
| `too-few-observations`, `invalid-weights`, `length-mismatch` | invalid_input | statistics, covariance, estimators | the statistic is not defined for these observations |
| `invalid-transform` | processing | transform nodes | a result is not finite |
| `invalid-frame-name` | invalid_input | `std.image.load`, `std.image.set_frame`, `std.fixture.locate` | the frame name is not valid |
| `stale-fixture` | invalid_input | `std.fixture.pose_for`, ROI nodes; `Session::placements_for` and `relate_images` (as a candidate's problem or the reason a chosen pose relates nothing) | a dynamic fixture is applied to an image of another acquisition |
| `image-not-found` | io | `std.image.load` | the file does not exist |
| `image-unreadable` | io | `std.image.load` | the file exists but cannot be read or decoded as an image |
| `localization-failed` | processing | `std.fixture.locate` | no part found (fewer foreground pixels than the minimum) |
| `localization-ambiguous` | processing | `std.fixture.locate` | the part has no distinct axis, so its orientation is undefined |
| `roi-outside-image` | invalid_input | `std.image.crop`, ROI nodes | the region covers no pixel of the image (or, with clipping `require_inside`, not only pixels of it) |
| `roi-empty` | invalid_input | `std.roi.mask`, `std.roi.statistics` | the region contains no pixel centre at all, wherever it is placed |
| `unsupported-pixel-format` | invalid_input | OpenCV nodes (`opencv.*`) | the image's pixel format is not one the node takes; it is never converted silently |
| `invalid-kernel-size` | invalid_input | OpenCV nodes with odd kernels (`opencv.imgproc.gaussian_blur`, `median_blur`, `adaptive_threshold`, `sobel`, `laplacian`, `convolve`, `gabor_kernel`) | the kernel size is even, or above 101 for a kernel given as a matrix |
| `invalid-range` | invalid_input | `opencv.core.in_range`, `std.segment.blobs` | Lower is above Upper; a filter minimum is above its maximum |
| `too-few-points` | invalid_input | OpenCV contour nodes (`opencv.imgproc.fit_ellipse` needs 5, `fit_line` 2, `match_shapes` 3, others 1) | the polygon has fewer vertices than the operation needs |
| `invalid-geometry` | invalid_input | OpenCV contour nodes; `std.homography.map_point`/`map_polygon` (processing) | a vertex is not finite, no ellipse or line fits the points, or a point lies behind a homography's projection |
| `invalid-channel` | invalid_input | `opencv.core.extract_channel` | the alpha channel of an rgb8 image |
| `invalid-distance-mask` | invalid_input | `opencv.imgproc.distance_transform` | the precise mask with a metric other than Euclidean |
| `invalid-derivative-order` | invalid_input | `opencv.imgproc.sobel` | both orders are 0, an order is not below the kernel size, or above 2 with a kernel size of 1 |
| `invalid-threshold` | invalid_input | `opencv.imgproc.canny` | a threshold is negative or not finite, or the low one is above the high one |
| `invalid-aperture` | invalid_input | `opencv.imgproc.canny` | the Sobel aperture is not 3, 5 or 7 |
| `odd-size` | invalid_input | `opencv.core.dct`, `opencv.core.inverse_dct` | the image has an odd width or height (OpenCV's cosine transform needs even sizes) |
| `empty-mask` | invalid_input | `opencv.core.channel_statistics`, `opencv.imgproc.masked_threshold`, `opencv.imgproc.white_balance` | the mask or reference selects no pixel, so no statistic or level exists |
| `invalid-table` | invalid_input | `opencv.core.lut` | the lookup table does not have 256 integer entries of 0–255 |
| `dark-reference` | invalid_input | `opencv.imgproc.white_balance` | a channel of the reference is black: no gain balances it |
| `invalid-colour` | invalid_input | `opencv.imgproc.colour_distance` | the colour is not `#rgb`, `#rrggbb`, `#rrggbbaa` or a known name |
| `invalid-threshold` | invalid_input | `opencv.imgproc.masked_threshold` | the fixed level is not a finite number |
| `opencv-error` | processing | OpenCV nodes (`opencv.*`) | OpenCV raised an error; the message is OpenCV's |
| `image-too-large` | invalid_input | OpenCV nodes (`opencv.*`); `opencv.imgproc.grab_cut` (Maximum Pixels) | a dimension of the image exceeds what an OpenCV matrix can hold (2³¹ − 1), or the image has more pixels than the node's explicit limit |
| `invalid-markers` | invalid_input | `std.segment.markers`, `opencv.imgproc.watershed`, `opencv.imgproc.grab_cut` | a pixel is both seed and background; a watershed marker is negative or there is no seed; a trimap value is not 0, 64, 192 or 255 |
| `invalid-initialization` | invalid_input | `opencv.imgproc.grab_cut` | not exactly one of rectangle and trimap; the rectangle covers under 2 × 2 pixels or the whole image; the trimap lacks foreground or background |
| `seed-outside-image` | invalid_input | `opencv.imgproc.flood_fill` | the seed point lies outside the image |
| `invalid-descriptors` | invalid_input | `std.features.*`, `std.descriptors.from_matrix` | a descriptor set whose matrix, count, element and metric disagree (binary needs Hamming and gray8 rows, float needs L2/L1/cosine and gray32f rows), or descriptors that do not correspond to the keypoints row by row |
| `incompatible-descriptors` | invalid_input | `std.features.match`, `opencv.flann.match` | the two sets differ in algorithm, element, dimension or metric |
| `unsupported-metric` | invalid_input | `opencv.flann.match` | float descriptors in a metric other than L2, which FLANN's KD-trees do not compare |
| `too-many-comparisons` | invalid_input | `std.features.match` | Query × Train exceeds Maximum Comparisons |
| `invalid-match-index` | invalid_input | `std.features.matched_points` | a match refers to a keypoint outside its list |
| `unsupported-model` | invalid_input | `opencv.video.find_transform_ecc` | a registration model the method cannot estimate (similarity for ECC) |
| `pattern-too-small` | invalid_input | `std.pattern.train` | the training region gives a template under 8 × 8 pixels |
| `pattern-without-contrast` | invalid_input | `std.pattern.train` | the template's used pixels are (nearly) uniform, so correlation is undefined |
| `too-many-poses` | invalid_input | `opencv.imgproc.find_pattern` | angles × scales exceed Maximum Poses |
| `weights-mismatch` | invalid_input | `std.fit.*` | the weights list is not as long as the points list |
| `too-many-points` | invalid_input | `std.fit.*` | more than 1 000 000 points |
| `invalid-region` | invalid_input | `std.caliper.*` | the caliper's length (rectangle width) is not positive or its projection width (height) is negative |
| `too-many-samples` | invalid_input | `std.caliper.*` | the caliper would need more than 4 000 000 samples (or 100 000 along it): use larger steps |
| `pattern-without-edges` | invalid_input | `std.pattern.find_shape` | the model's template has fewer than 8 edge points above the contrast (nothing to match by direction) |
| `too-many-levels` | invalid_input | `std.pattern.find_shape` | a pyramid level asked for keeps fewer than 8 edge points of the template |
| `pattern-not-found` | io | `std.pattern.load` | the model file does not exist |
| `invalid-pattern-file` | invalid_input | `std.pattern.load` | the model file is not an `openvision.pattern` file of a version this build reads, or its template or mask files are missing or malformed |
| `checksum-mismatch` | invalid_input | `std.pattern.load`, resource export, import and inspection | the model's content does not give the checksum recorded in its file |

Resource files (ADR 0042, ADR 0057; `ov resource …`, MCP `export_resource`, `inspect_resource`, `reference_resource`, `preview_resource`, `create_resource`, the desktop's Save as file, Use a saved file and Resources panel; a loader node reports them as its error code):

| Code | Where | Meaning |
| --- | --- | --- |
| `no-resource-format` | export | no resource format is registered for the value's type |
| `unknown-resource-format` | import, inspect | the file name ends with no registered format's suffix |
| `wrong-file-suffix` | export | the destination does not end with the format's suffix |
| `destination-missing` | export | the destination's folder does not exist |
| `resource-exists` | export | a file of the resource exists and replacing was not asked for |
| `resource-too-large` | export, import | the files of one resource together exceed the format's bound |
| `invalid-resource-name` | export, import | a format named a companion file outside the main file's folder, or one file twice |
| `resource-not-found` | import | a file of the resource does not exist (`std.pattern.load` reports `pattern-not-found`) |
| `resource-unreadable` | import | a file exists but cannot be read, or is not a file |
| `incompatible-resource-version` | import | the file's format version is newer than this build reads |
| `write-failed` | export | a file could not be written or renamed into place (temporary files are removed) |
| `verification-failed` | export | the written files do not read back as the value (the files stay; nothing is reported as saved) |
| `plot-unavailable` | session plot | the last run holds no plot at that output and index (none yet, released, or an index past the output's plots) |
| `plot-failed` | session plot | the type's plot function failed or panicked on the value (contained) |
| `resource-unavailable` | session export | the last run holds no saveable value at that output (none yet, or released when the next run finished or the document changed) |
| `no-resource-loader` | reference | the format names no node that loads its files |
| `invalid-pattern-model` | export | a pattern model whose fields are inconsistent |
| `invalid-tolerance-file` | `example.tolerance.load` | the example extension's tolerance file is malformed |
| `no-resource-source` | create, preview | the format cannot be created from another file |
| `wrong-source-file` | create, preview | the source file's name does not end with one of the format's source suffixes |
| `invalid-resource-options` | create, preview | the options are not a JSON object, or a field is not what the format's options schema says |
| `extension-panicked` | create, preview | the format's source panicked (contained; nothing is written) |
| `not-a-resource-loader` | replace | the node is a structured operation, not a loader |
| `wrong-resource-format` | replace | the new file is of a format the node does not load |
| `invalid-model-id`, `invalid-model-version`, `invalid-model-task`, `invalid-configuration` | create (`openvision.model`), `ai.model.describe` | the model's id, version, task or pre/postprocessing configuration is not valid |
| `invalid-callout` | create (`example.tolerance`) | the example extension's source line is not a callout like `12.5 +0.1 -0.05` |
| `invalid-preprocessing`, `invalid-postprocessing` | create (`openvision.model`), `ai.model.describe` | the recorded preprocessing or postprocessing has an unknown field, a value out of range, or names an input or output the model does not have (ADR 0058) |
| `no-starter` | starter | the resource's format offers no starter workflow |
| `no-preprocessing`, `no-postprocessing` | starter (`openvision.model`), `ai.preprocess` | the model resource records no preprocessing, or no decoder to try it with |
| `invalid-starter` | starter | the starter workflow does not parse or compile against the registry (nothing is written) |
| `workflow-exists` | starter | the workflow file exists and replacing it was not asked for |
| `unknown-preset` | `ov resource create --preset` | the format's source has no preset of that id |

| `roi-too-large` | invalid_input | `std.roi.mask`, `std.roi.statistics` | the region's bounding box spans more than 10⁶ pixels in a direction, so it is not rasterized |
| `calibration-mismatch` | invalid_input | `std.measure.distance`, `std.measure.area`, `std.measure.foreground_area`, `std.image.calibrate` | the calibration is for another frame than the points, region or image measured |
| `invalid-tolerance` | invalid_input | `std.measure.within_tolerance` | a tolerance is negative or not finite |
| `analysis-empty-region` | (session) | `Session::image_histogram`, MCP `image_histogram` | the rectangle lies outside the image or is empty |
| `analysis-not-finite` | (session) | `Session::image_profile`, MCP `image_profile` | an end point of the profile is not finite |
| `analysis-too-long` | (session) | `Session::image_profile` (over 100 000 samples), MCP `image_profile` (over 4096) | the profile has too many samples |
| `analysis-unsupported-format` | (session) | `Session::image_histogram`, `Session::image_profile` | the image is not 8-bit (`gray16`, `gray32s`, `gray32f`): read its values instead |
| `pixel-mapping-unsupported` | invalid_input | `std.image.crop`, ROI nodes, `std.fixture.locate` | the image's pixels are rotated, sheared or scaled in its frame in a way the node does not handle (ADR 0032) |
| `invalid-raster-overlay` | invalid_input | `std.draw.mask`, `std.draw.heatmap`, `std.draw.raster`, `std.color_map.make` | a raster overlay that cannot be drawn as asked: wrong pixel format for its kind, a mask or label image interpolated, an empty value range, a malformed palette (ADR 0033) |
| `overlay-not-renderable` | invalid_input | `std.draw.render` | an overlay cannot be rendered into the image: text (unless omitted explicitly), another frame, a raster of another acquisition, a float image (ADR 0033) |
| `raster-overlay-limit` | (problem of a raster overlay, not an error) | session presenting a run | more raster overlays than a run stores (32, 256 MiB); the raster is listed without handles (ADR 0033) |
| `invalid-calibration` | invalid_input | `std.image.calibrate`; (session) `image_calibration` | the calibration has no identity or no positive finite size |
| `unsupported-format` | invalid_input | `std.image.to_grayscale`, `example.invert`, `std.segment.*` | the node needs 8-bit channels and received a `gray16`, `gray32s` or `gray32f` image; a segmentation node received a mask that is not gray8, a label image that is not integer, or a multi-channel intensity image |
| `unsupported-interpolation` | invalid_input | `std.image.resize`, `std.image.rotate`, other resampling nodes | bilinear or area interpolation of a `gray32s` image (a label map) would invent labels, use nearest; area interpolation of anything but a resize or letterbox (a rotation, a mapping into a frame) |
| `images-not-registered`, `no-frame-relationship`, `invalid-pixel-mapping` | (session) | `relate_images` | two images have no known spatial relation, or a pixel mapping is not invertible (ADR 0032) |
| `ambiguous-placement` | (session) | `relate_images` | several poses of the last run (matches) relate the two images differently; the candidates are listed, one is chosen with `through` |
| `unknown-placement` | (session) | `relate_images` with `through` | the last run has no pose at that node, port and index |
| `placement-not-between-images` | (session) | `relate_images` with `through` | the chosen pose places neither image's frame in the other's |
| `invalid-placement` | (session) | `relate_images` with `through` | the chosen pose is not finite or its scale is not positive |
| `uncalibrated` | (session) | `image_calibration`, `measure_image` | the image has no calibration: measurements are in pixels |
| `measure-invalid-shape`, `measure-too-few-points`, `measure-unknown-unit` | (session) | `measure_image` | the shape or the unit cannot be measured |
| `rank-too-large`, `tensor-too-large` | invalid_input | tensor construction (`ov_core::Tensor`, every `std.tensor.*` node that builds one) | more than 16 axes, or more than 4 GiB of elements (ADR 0046) |
| `shape-mismatch` | invalid_input | `std.tensor.from_values`/`from_integers`, `concatenate`, `stack`, `normalize` | the number of values does not fit the shape, or shapes differ outside the joined axis, or a per-axis list has the wrong length |
| `out-of-bounds`, `invalid-axis`, `invalid-index`, `invalid-reshape`, `invalid-broadcast` | invalid_input | tensor views and `std.tensor.*` shape nodes | a view would reach outside its buffer; an axis or index does not exist; the shape cannot hold the elements; shapes do not broadcast (both named) |
| `element-type-mismatch` | invalid_input | `std.tensor.elementwise`, `compare`, `select`, `concatenate` | two tensors of different element types: nothing is promoted, cast first |
| `unsupported-element-type` | invalid_input | tensor nodes (an operation not defined for bool or integers: softmax, sigmoid, normalise …), `.npy` export of bf16, `.npy` files of other types | the element type has no meaning for the operation or the file |
| `integer-overflow`, `division-by-zero` | invalid_input | `std.tensor.elementwise`, `abs`, `reduce` (sums) | integer arithmetic is checked, never wrapped |
| `out-of-range` | invalid_input | `std.tensor.cast` (without Saturate), `from_values`, `from_integers`, `full`, `quantize` (NaN) | a value does not fit the target element type; NaN has no integer value |
| `empty-reduction`, `invalid-k`, `invalid-split`, `invalid-shape` | invalid_input | `std.tensor.reduce` (min/max of nothing), `argmax`/`argmin`, `top_k`, `split`, construction nodes | the result is undefined, K exceeds the axis, sizes do not add up, a dimension is negative |
| `too-many-elements` | invalid_input | `std.tensor.to_list` | more elements than the limit: tensors are not turned into long lists by accident |
| `unsupported-conversion` | invalid_input | `std.tensor.to_image` | no pixel format holds the element type and channel count exactly |
| `not-on-host`, `device-error` | invalid_input | tensor element access, device buffers | the elements live on a backend's device; copying them failed |
| `invalid-quantization`, `invalid-tensor-placement` | invalid_input | `std.tensor.quantize`/`dequantize`, `Tensor::with_quantization`/`with_placement` | scale not positive and finite, zero point outside the type; placement axes not two distinct axes |
| `tensor-unavailable` | invalid_input | `Session::tensor_window`, MCP `inspect_tensor`, the desktop's tensor window | the output is not a tensor of the last run (no run, another type, not kept) (ADR 0056) |
| `not-a-tensor`, `file-unreadable` | — (CLI) | `ov tensor` | the resource file holds another type; the file cannot be read |
| `invalid-npy`, `invalid-tensor-file`, `tensor-not-found` | invalid_input / io | `core.tensor.load`, `Tensor::from_npy`, resource inspection | a malformed `.npy` or `*.ovtensor.json` file, or none |
| `unknown-backend`, `no-backend-for-format`, `backend-unavailable` | invalid_input | `ai.infer`, `ai.model.inspect`, `ai.model.load` (format from the suffix) | the named backend is not registered; no registered backend reads the model's format; the backend (or every backend for the format) reports itself unavailable, with its reason (ADR 0047) |
| `device-unsupported-model` | invalid_input | `ai.infer` | the model cannot run with every node on the chosen non-CPU device, and falling back to the CPU is disabled for such sessions; `prefer` and `automatic` then run it on the CPU and say why (ADR 0060) |
| `device-unavailable` | invalid_input | `ai.infer` | the device policy cannot be met: the device or provider does not exist or is not usable now. Only the `prefer` and `automatic` policies fall back, to the CPU, and say why in `fallback` (ADR 0055) |
| `remote-not-permitted`, `remote-unavailable`, `remote-timeout`, `remote-refused`, `remote-failed`, `remote-model-unknown`, `remote-request-too-large`, `remote-response-too-large`, `remote-malformed`, `remote-version` | invalid_input | a remote backend (`ov_core::inference::remote`) | no data-sharing acknowledgement; the transport could not connect, timed out or was refused; the server answered with an error; the server does not hold the model (models are never uploaded); a size limit; a message that is not the contract's or of another version. Nothing selects another backend after any of them (ADR 0055) |
| `model-not-found`, `model-unreadable`, `model-too-large` | io / invalid_input | `ai.model.load` | the model file is missing, not a readable regular file, or larger than 2 GiB |
| `external-data-refused` | invalid_input | model reading and backends (`ModelArtifact::companion`) | a model asked for a file outside its folder (a directory, `..`, an absolute path), or through a symbolic link |
| `invalid-model`, `unsupported-model`, `unsupported-operator` | invalid_input | backends through `ai.model.inspect` and `ai.infer` | the model file is malformed; it is not one the backend runs, or uses a type tensors cannot hold; it uses an operation the backend does not have |
| `runtime-defect` | invalid_input | `openvision.onnx` through `ai.infer` | the model uses an operator the loaded ONNX Runtime computed wrongly in the backend's self-check (pooling operators, M6.5-M): the model is refused instead of giving wrong results that look valid (docs/onnxruntime.md, known issues) |
| `invalid-option` | invalid_input | `openvision.onnx` through `ai.infer` | a backend session option has a value the backend does not know (`optimization`: disable, basic, extended, layout or all) |
| `missing-model-input`, `unexpected-input`, `input-mismatch` | invalid_input | `ai.infer` (`ModelSchema::check_inputs`) | an input of the model is not given; a tensor the model has no input for; an element type, rank, fixed or symbolic dimension does not match |
| `unexpected-output` | invalid_input | `ai.infer` (`ModelSchema::check_outputs`) | the backend returned something other than the model declares |
| `inference-failed`, `out-of-memory`, `backend-panicked` | invalid_input | backends | the runtime failed; a device ran out of memory; a backend panicked during discovery or inspection (contained) |
| `missing-tensor`, `duplicate-name`, `invalid-options` | invalid_input | `ai.tensor_map.*`, `ai.infer` | no tensor of that name; a name given twice; a negative thread count |
| `model-not-described` | (resource) | export of an `ai.model` | a model is saved only with an identity: describe it first (ADR 0049) |
| `invalid-model-id`, `invalid-model-version`, `invalid-configuration` | invalid_input | `ai.model.describe` | the id is not lowercase dotted words; the version is empty or has spaces; pre- or postprocessing is not a JSON object |
| `model-version-mismatch` | invalid_input | `ai.model.open` | the file holds another version or checksum than the workflow names; an upgrade is an explicit edit |
| `model-schema-changed` | invalid_input | `ai.infer` | the backend reads the model with other inputs or outputs than were recorded when it was described |
| `invalid-model-file` | (resource) | `ai.model.open`, resource inspection | a malformed `*.ovmodel.json` |
| `invalid-size` | invalid_input | `std.image.pad`, `std.image.center_crop` | a margin outside 0–65536, a result above 65536 pixels, or a crop larger than the image (ADR 0050) |
| `invalid-box`, `invalid-pixel-mapping` | invalid_input | `ai.boxes.to_frame`, `ai.points.to_frame`, `ai.grid.to_image` | a box with a non-finite coordinate; a reference image whose pixels do not map invertibly into its frame |
| `label-mismatch`, `invalid-activation`, `invalid-class` | invalid_input | `ai.classify`, `ai.detect` | labels and classes differ in number; softmax asked for one score per box; a class index that is negative or fractional (ADR 0051) |
| `overlapping-instances`, `invalid-label` | invalid_input | `ai.instances.flatten` (policy `reject`), `ai.segment.semantic` | two instance masks cover one pixel; the unassigned label does not fit in i32 (ADR 0052) |
| `invalid-shape`, `shape-mismatch`, `invalid-box` | invalid_input | `ai.segment.box_masks` | box masks are not `[N, 1, M, M]` or `[N, M, M]`; boxes, masks, scores or classes differ in number; a box corner is not finite (ADR 0052) |
| `empty-inspection` | invalid_input | `ai.anomaly.decode` | the inspection mask leaves no cell, or every inspected value is NaN (ADR 0053) |
| `incompatible-embeddings` | invalid_input | `ai.embedding.compare`, `ai.embedding.nearest` | embeddings of different models or dimensions; a matching length is not enough (ADR 0054) |
| `label-mismatch`, `invalid-class` | invalid_input | `ai.keypoints.decode`, `ai.embedding.nearest`, `ai.ocr.ctc_decode` | names or labels differ in number from keypoints or references; an alphabet that does not match the classes; a blank index outside the classes (ADR 0054) |
| `invalid-shape`, `invalid-scores`, `label-mismatch` | invalid_input | `example.decode.margin` (example extension) | the scores are not a `[N]` or `[1, N]` vector or are empty; a score is not finite; labels and scores differ in number |
| `no-prompt`, `frame-mismatch`, `invalid-prompt` | invalid_input | `ai.prompts.to_tensors` | neither point nor box; a prompt and the image have no common frame; a point or box that is not one |

Run status: `completed`, `failed`, `cancelled`. Each published output is
`valid` with a value, or `invalid` with a reason. A part that fails its
criteria is a **completed** run with a valid `false`; a run that could not
measure is **failed** with invalid outputs. The two never collapse into one
another.

### Error codes outside a run

Errors of tools rather than nodes have codes too:

- the editing session and patches: [editing-session.md](editing-session.md)
  and [transactions.md](transactions.md);
- the calibration studio (CLI, MCP, desktop; [calibration.md](calibration.md)):
  `unknown-method`, `unknown-parameter`, `invalid-parameter`,
  `unknown-view`, `unknown-status`, `wrong-resource-type`, `no-target`,
  `no-calibration`, `no-project`, `task-running`, `nothing-to-undo`,
  `stale-revision`, `calibration-out-of-date` (something changed since it was
  computed), `overlay-failed`; `mapping-unavailable` when the viewer is asked
  to measure through an output that is no mapping;
- datasets and batches (`dataset-io`, `dataset-format`, `unknown-sample`,
  `dataset-too-large`, `dataset-invalid`; session error kinds `dataset`
  and `batch`): [datasets.md](datasets.md);
- the expression tried against the last run (`Session::evaluate_expression`,
  [expressions.md](expressions.md)): `no-run` (nothing ran yet),
  `expression-unavailable` (the registry cannot check expressions),
  `expression-evaluation` (checked, but computing it failed: the type is
  still given), besides the codes of checking (`expression-syntax`,
  `type-mismatch`, `unknown-…`);
- experiments ([experiments.md](experiments.md#experiments)):
  `not-an-experiment`, `path-outside-folder`, `nothing-chosen` when old
  experiments are deleted; a profile or recording that was stopped ends with
  `cancelled` and keeps nothing;
- the MCP server (`invalid-arguments`, `permission-denied`,
  `path-outside-roots`, `unknown-document`, `agent-tool-failed`, …):
  [mcp.md](mcp.md#conventions).

An extension's agent tool that breaks the contract fails registration with
`RegistryError::InvalidAgentTool` ([agent-tools.md](agent-tools.md)).

### Expressions at run time

An input bound to an expression is evaluated when its node gathers its
inputs; a variable computed by an expression when it is first read. A failing
evaluation (integer overflow, division by zero, a non-finite result, an index
out of range, a failing function) is a failure of that node with kind
`invalid_input`: its dependants are skipped and published outputs it feeds
are invalid. It is never a wrong value and never a rejected part. See
[expressions.md](expressions.md#evaluation-failures).

### Determinism and observability

Given the same workflow, registry and inputs, results and reports are
identical, whatever the number of threads; only times and thread numbers
differ. Every run returns per-node status, error, duration (monotonic clock),
when the node was ready and when it started, plus total wall time; total minus
the time in which any node ran is engine overhead
([ADR 0076](adr/0076-profiles.md)). What is reported
about subgraph runs, at which level and within which bounds, is in
[tracing.md](tracing.md).

### Capabilities

Definitions declare `stateful`, `deterministic`, `side_effects` and
`reads_files`. The engine acts on them:

| Capability | What follows |
| --- | --- |
| `side_effects` | Keeps its place among all steps with effects or a view of the world outside; never left out of a run, taken from a cache or run at the same time as another iteration |
| `stateful` | Never taken from a cache; loops around it run in turn |
| not `deterministic` | Never taken from a cache, keeps its order relative to effects |
| `reads_files` (not `deterministic`) | As `deterministic`, as long as the files it named with `ExecContext::depends_on` are what they were |

### Results used again

A host that runs a workflow often gives the run a `Cache`
([ADR 0075](adr/0075-results-used-again.md)). A step whose type, settings,
versions and inputs are what they were is not run; its report says `reused`,
or why it ran. Steps inside a loop that receive nothing that changes in it run
once per loop, with or without a cache (`invariant`).

### The plan as data

`Plan::describe()` ([ADR 0073](adr/0073-the-plan-as-data.md)) says what each
step waits for and why, what can run at the same time, whose results can be
used again, and the plan's identity.

Implemented since this list was first written, and documented elsewhere:
subgraph calls ([subgraphs.md](subgraphs.md)); `if`, `match`, `for_each`,
`repeat` ([control-flow.md](control-flow.md)); state variables, effects and
`try` ([state-and-effects.md](state-and-effects.md)); variables with scope
([variables.md](variables.md)); breakpoints, pause and stepping in the
one real run ([debugging.md](debugging.md)).

## Planned

- Leaving out steps whose values nobody reads, and computing constant parts
  when the plan is made (`RunOptions::target` already runs only what is asked
  for).
- Event-driven and streaming execution on top of the same plan/executor.
- Async and hardware nodes (Tokio introduced when the first one is built).
- Run to node and conditional breakpoints ([debugging.md](debugging.md)).
- Node lifecycle beyond `execute`/`reset`/`end_run`: prepare, shutdown,
  state serialization, training.
- A serializable plan as the basis of the exported runtime.

## Codes of datasets and studies

The services `ov-data`, `ov-eval` and `ov-train` answer a refusal with `code` and
`message`; the command line, MCP and the desktop pass both on. Findings of
checks, problems of an import and losses of an export have codes of the same
kind.

| Codes | When |
| --- | --- |
| `dataset-not-found`, `folder-not-empty`, `unsupported-format-version`, `invalid-record`, `invalid-file`, `io`, `write-failed` | a dataset is opened, made or written |
| `resource-missing`, `resource-changed`, `resource-corrupted`, `invalid-checksum` | a file is gone, a linked one is another now, a stored one does not fit its name |
| `dataset-busy`, `externally-changed`, `revision-conflict`, `draft-changed` | somebody else writes; the draft is not the one the request was made for |
| `person-required`, `reason-required`, `locked-partition`, `partition-locked`, `annotation-locked`, `path-not-allowed`, `forbidden-effect` | it is not allowed, or only to a person, or only with a reason |
| `unknown-sample`, `-annotation`, `-class`, `-field`, `-attribute`, `-partition`, `-version`, `-view`, `-study`, `-result`, `-level`, `-input`, `-output`, `-variable`, `-contribution` | a name nobody has |
| `invalid-annotation`, `-geometry`, `-mask`, `-text`, `-measurement`, `-name`, `-tag`, `-schema`, `-field`, `-partition`, `-edit`, `-selection`, `-query`, `-split`, `-rule`, `-gate`, `-option`, `-parameter`, `-table`, `-predictions`, `-workflow`, `-result`, `-vector`, `-source` | what was sent is not one |
| `geometry-not-allowed`, `wrong-coordinate-frame`, `not-finite`, `raster-mismatch`, `no-mask-type`, `class-in-use`, `class-retired`, `class-conflict`, `field-in-use`, `partition-in-use` | it does not go with the class, the image or what is there |
| `format-unsupported`, `ambiguous-format`, `unsupported-image`, `missing-image`, `missing-mask`, `missing-annotation`, `ambiguous-match`, `outside-source`, `file-too-large`, `too-many-files`, `image-size-mismatch`, `orientation-ignored`, `import-conflict`, `different-license`, `invalid-metadata`, `box-made-up` | an import, or one of its files |
| `target-not-empty`, `file-exists`, `outside-target`, `nothing-to-export`, `sample-left-out`, `unconfirmed-left-out`, `geometry-converted`, `positions-rounded`, `labels-joined`, `…-not-kept` | an export, and what it loses |
| `no-version`, `not-frozen`, `nothing-to-freeze`, `invalid-annotations` | a version is needed, or cannot be made |
| `parts-overlap`, `abnormal-in-training`, `nothing-to-learn` | training data |
| `wrong-output-type`, `prompt-not-supported`, `missing-input`, `contribution-panicked`, `wrong-contribution`, `unsupported-transform`, `not-representable` | a workflow or an extension in the services |
| `study-changed`, `study-incomplete`, `no-samples`, `no-scores`, `no-readings`, `mixed-units`, `mixed-tolerances`, `nothing-in-common`, `too-many-runs`, `metric-failed`, `evaluation-failed`, `invalid-report` | studies and measurements |
| `unknown-training-backend`, `unknown-architecture`, `environment-missing`, `unsupported-worker`, `unsupported-protocol`, `worker-ended`, `worker-failed`, `worker-error`, `invalid-answer`, `training-backend-panicked` | a training backend is not there, not installed, or ended ([training-worker.md](training-worker.md)) |
| `unknown-experiment`, `experiment-ran`, `experiment-busy`, `invalid-name`, `not-running`, `not-trained`, `too-many-experiments`, `data-changed`, `disk-budget-exceeded`, `memory-budget`, `interrupted` | an experiment |
| `device-unavailable`, `unsupported-precision`, `wrong-task`, `invalid-size`, `missing-weights`, `missing-characters`, `unknown-initialization`, `weights-changed`, `wrong-normalization`, `nothing-to-train`, `too-few-classes`, `too-few-samples` | a training cannot begin as it was asked for |
| `loss-not-finite`, `unknown-checkpoint`, `checkpoint-changed`, `invalid-checkpoint`, `incompatible-checkpoint` | while it learns, or goes on from a checkpoint |
| `no-area`, `no-direction`, `not-one-thing`, `several-classes`, `no-known-text`, `no-image`, `preprocessing-failed` | a sample that cannot be prepared for the task; counted in the contract |
| `export-failed`, `export-differs`, `unsupported-variant`, `unknown-model`, `model-exists`, `model-changed`, `model-approved`, `not-compatible`, `not-evaluated`, `wrong-stage`, `wrong-model`, `wrong-study`, `no-direct-evaluation` | a model, its proof and its release |
| `transfer-not-allowed`, `remote-not-local`, `remote-unreachable`, `remote-silent`, `remote-failed`, `invalid-address`, `invalid-token`, `wrong-token` | training on another computer |
| `unknown-selector`, `unknown-selection`, `invalid-selection`, `nothing-annotated`, `selector-panicked` | choosing samples |
| `probed` | a run that was stopped on purpose before a node, to see what the node is given (previews); no result of an inspection |
| `preview-not-approximable`, `preview-without-node`, `preview-not-limitable`, `preview-not-comparable`, `unknown-node` | a preview that cannot be shown as asked for ([experiments.md](experiments.md#previews)) |
| `no-current-result`, `no-result-before` | two results that cannot be compared: the document has not run as it is now, or not as it was before its last change ([experiments.md](experiments.md#what-differs)) |
| `promotion-conflict`, `nothing-chosen`, `unknown-change`, `stale-content`, `no-workflow` | taking an experiment over |
| `file-exists`, `no-failure`, `unknown-event`, `unknown-run`, `files-missing`, `cannot-repeat`, `not-an-image`, `unknown-function`, `different-formats`, `resource-comparison-panicked` | recordings and other operations on workflow files |
| `invalid-name`, `invalid-description`, `newer-format`, `unknown-template`, `folder-not-empty` | the identity of a project and new projects from templates ([projects.md](projects.md#identity)) |
| `unknown-download`, `licence-not-confirmed`, `integrity-mismatch`, `unsupported-source`, `no-downloader`, `download-failed`, `unpack-failed` | fetching an optional pretrained model ([projects.md](projects.md#pretrained-models)) |
| `unknown-task`, `queue-full`, `over-budget`, `shutting-down`, `task-panicked` | tasks ([tasks.md](tasks.md)) |
| `training-not-allowed` (MCP) | the server was not started with `--allow-training` |
| `answer-too-large` (MCP) | more than 200 000 bytes for an agent |
