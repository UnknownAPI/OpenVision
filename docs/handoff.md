# Handoff

The state of development for the next session. Update it at every push that
ends a session or an increment.

Last updated: 2026-12-11 (M6.5 final regression and CI recorded, rows 98 and 99; the milestone awaits the owner's decisions).

## Branches

| Branch | Content | State |
| --- | --- | --- |
| `main` | Milestones 1–6 | PR #5 merged at `019309f` on 2026-12-11 with the owner's approval, the 13 M6 deferrals approved; tree equal to `f336213` (CI run 48660574542, ten jobs green) |
| `claude/m6.5-deep-learning-inference` | Milestone 6.5 (deep learning and AI inference) | started from `main` at `019309f`; draft PR; merging needs the owner's explicit approval |
| `claude/m6-classical-vision` | merged work (PR #5) | still on the remote; deleting it needs the owner's approval |
| `claude/m5-vision-studio` | merged work (PR #4) | still on the remote; deleting it needs the owner's approval |
| `claude/m4-spatial-foundations`, `claude/m4.1-quantities-geometry`, `claude/m4.5-agent-access` | merged work | still on the remote; deleting them needs the owner's approval |

## Where things stand

- Specification: [specifications/m5-vision-studio.md](specifications/m5-vision-studio.md);
  status per criterion in the roadmap's Milestone 5 table.
- **M5.0 (closing M4).** A read-only test interface
  (`window.__openvisionTest`, `viewer/probe.ts`; debug builds started with
  `OV_E2E_DEVTOOLS_PORT` only) reports each viewer's transform, handles,
  mode and readiness. `roi-editing.mjs` and `spatial.mjs` drag handles with
  real mouse input in the built application on windows-latest; M4 rows
  29–32 and 55 are done with that evidence (CI run 48298545560 on
  `e4e1a5b`).
- **M5.1 (viewer).** ADR 0027: Canvas 2D over a tiled raster: an overview
  of ≤1024 pixels, then 512-pixel tiles (`ovimage://…?x=&y=&w=&h=&level=`,
  `encode_region`, OVRG) of the visible area, LRU cache 256 MiB; exact
  readout from level-0 tiles; keyboard navigation; device-pixel-ratio
  handling. `large-image.mjs` (6000×4000) verifies it in the built app.
  `viewer_bench` figures in benchmark-results.md. Doc: image-viewer.md.
- **Inspection.** Histograms and intensity profiles from source pixels
  (`ov_session::analysis`, session, desktop commands, viewer *Histogram* and
  *Profile tool*, MCP `image_histogram`/`image_profile`), verified against a
  generated image's formula in the built app.
- **Pins and comparison.** `Session::pin_image` (bounded, new handles,
  survives runs), MCP `pin_image`, viewer *Pin*/*Unpin*, a *Compare* pane
  with *Link views* for images of the same geometry. Driven in the built
  app by `compare.mjs`.
- **Graph productivity.** Copy/paste (`Session::copy_nodes`,
  `paste_commands`: ordinary edit commands with fresh ids, applied as one
  batch; Ctrl+C/Ctrl+V on the canvas) and visual node groups (layout
  sidecar `groups`, `set_group`; version 3 only when a group exists; frames
  on the canvas). Notes on the canvas (`CanvasComment`, `set_comment`),
  group colours, align/distribute, fit selection, find node, and one undo
  history for edits and layout steps (ADR 0031; layout version 4 only with
  a note or a coloured group). `e2e/graph-editing.mjs` (sixteenth scenario,
  16 checks, local Windows 11) drives moves with undo/redo, multi-select,
  align, a coloured group, a note, find, copy/paste and the saved layout.
- **Overlay layers.** Layer list in the viewer (visibility, order, colour,
  width, opacity, hide all, global opacity) and click-to-pick
  (`viewer/layers.ts`, `OverlayLayers.svelte`). Presentation state only.
  Layer toggles are driven in the built app by `vision-studio.mjs`.
- **Placed overlays and drawings.** Run overlays of another frame are drawn
  through the run's one placement (`place_overlays`); `std.draw`,
  `std.draw.merge` and composite overlays (ADR 0028) colour and label
  shapes from expressions; `example.ring_check` uses them.
- **Datasets and batches.** `ov_session::{Dataset, OpenDataset, DatasetEdit}`
  (`*.ovdata.json`) and `Session::begin_batch` → `BatchJob::execute`
  (accepted/rejected/invalid/cancelled, agreement with expected);
  `ov dataset`, `ov batch --json`; `examples/fixtured-inspection/parts.ovdata.json`.
  Desktop: the Dataset tab (browse, step with arrows, classify, tag, run
  a batch, cancel) — driven in the built app by `datasets.mjs`; the Tauri commands are
  compiled on Windows, Linux and macOS CI. See docs/datasets.md.
- **Recomputation.** `DocumentState::recompute` (policy from declared
  capabilities, blockers with codes), `inputs_revision` on documents and
  runs (out-of-date results), obsolete runs refused with `superseded`;
  desktop toolbar switch *on change* (debounced), driven in the built app
  by `compare.mjs`.
- **Debugger.** `ov_engine::DebugControl` in `RunOptions::debug` pauses
  the one real run before/after any node at any depth: breakpoints, pause,
  continue, step over/into/out, run to a node (`run_to`, inspector
  *Run to here*); a pause carries the values of every graph around it
  (`around`); paused images show in the viewer without pinning;
  cancellation ends a pause; paused time is
  excluded from the budget and durations (ADR 0029, docs/debugging.md,
  `crates/ov-engine/tests/debugging.rs`). Session `RunRequest::debug`,
  `Session::pause_view`; Tauri `debug_workflow`, `debug_state`,
  `debug_command`, `set_breakpoints`, `debug_run_to`; desktop inspector breakpoints,
  toolbar controls (Ctrl+F5, F8, F10, F11, Shift+F11), Debug tab. Component
  tests on Linux; `e2e/debugging.mjs` (twelfth scenario) passed with 9
  checks in CI run 48312297247 on `3232bc0`, and with 14 (run to node,
  paused images) locally on Windows 11 after the run-to change.
- **Drawing geometry.** `OverlayDefinition::with_creation(Gesture, …)`,
  `Registry::create_value`, `TypeDefinition::creation`,
  `Session::create_geometry` (through a placement too), Tauri
  `create_geometry`; viewer draw tool (click, drag, clicks) with backend
  previews, one edit per drawing; std geometry and the example annulus
  (ADR 0030). Component tests on Linux; `roi-editing.mjs` draws, undoes
  and redoes a circle with real mouse input (CI run 48313891776 on
  `a3b2722`, 33 checks). MCP `create_geometry` and the gesture in
  `search_catalog`.
- **Functions.** `DocumentState::functions` (`ov_session::function_index`):
  where each subgraph is used at any depth, what it runs, recursion, node
  types; `duplicate_subgraph`; MCP view `functions`; the node library
  shows uses (opening one goes to its graph and selects the node),
  dependencies and a duplicate button. Headless and component tests only.
- CI run 48313891776 on `a3b2722` (drawing): green, all twelve scenarios.
  CI run 48312297247 on `3232bc0` (debugger): green, all twelve scenarios.
  CI run 48309559437 on `00bd64d` (recomputation): green. CI run
  48308538123 on `3ecbe97`: all eleven scenarios passed, `roi-editing.mjs`
  with 29 checks; every scenario gates the build.

- **Demonstration.** `examples/vision-studio` (workflow, dataset with good,
  defective and four invalid samples, test suite) with headless, MCP and
  built-app scenarios (`e2e/vision-studio.mjs`, thirteenth). The application
  opens a dataset given as second argument. `std.image.load` has error codes;
  `dataset_folder` is absolute. Shared-service table in mcp.md; compatibility
  test over every example; MCP `functions` view. `vision-studio.mjs`
  passed with 27 checks in the Desktop (windows-latest) job of CI run
  48321168194 on `692cb1c` and locally on Windows 11; rows 8, 34, 37, 38,
  39 and 48 are done with that evidence.
- **Fixes from the first local Windows session (2026-12-09).** A race in
  the engine test `stepping_over_into_and_out_of_a_subgraph…` (a second
  step could arrive after the run had paused again) failed CI run
  48321168194; the "not paused" checks now run after the run ended. The
  scenario saved before an undo had reached the document; `saved()` waits
  for "Modified" first. The viewer centred at 100 % half a device pixel off
  in a panel of odd size (`centered` snaps when given the ratio), and kept
  a stale readout when the view changed by key or button under a still
  pointer (it now re-reads the pixel under the pointer).
- **Viewer accuracy, HiDPI and layout (increment after b743945).** The
  canvas is sized from the observed device-pixel box (a fractional panel no
  longer gets a rescaled canvas). `OV_E2E_SCALE` (`1` default, `2`,
  `native`) and `page.emulate` in `e2e/cdp.mjs`; a closed DevTools
  connection now fails the scenario instead of hanging it. New scenario
  `e2e/hidpi.mjs` (fourteenth, 106 checks): ratios 1, 2 and native at
  odd and even sizes. Native ratio 2 verified on the 200 % Windows machine.
  Layout: structured fields stack their label (no sideways scroll in the
  Workflow panel), the type picker is capped at the panel width, the
  viewer's status line wraps between items. `layoutProblems` in
  `e2e/viewer.mjs` checks this in `hidpi.mjs` and `vision-studio.mjs`;
  the latter now asserts each shown sample's run input.
- **Geometry editing tools.** `HandleRole` in the SDK (`Overlay::with_role`;
  std geometry and the example annulus); Shift constrains drags by role and
  drawing drags to 45° steps (`viewer/constrain.ts`); a selected handle is
  moved by typed x/y or arrow keys through `move_handle`, one undo step
  each; polygon edge handles insert vertices. `roi-editing.mjs` (44 checks)
  drives it in the built app. ADR 0025 amended.

- **Closing M5 (2026-12-09, after the owner's M6 brief).** Linked views
  through a shared spatial anchor (ADR 0032, `ov_session::relate`); raster
  overlays as handles with colour maps and `std.draw.mask/heatmap/raster/
  render` (ADR 0033, `examples/raster-overlays`); the viewer's temporary
  measurement tools through the calibration query (`measure_image`,
  `image_calibration`); application-defined outcomes in datasets and
  batches (dataset format 2, `openvision.batch` version 2,
  `examples/inspection-outcomes`); raster and desktop performance figures
  (`m5_bench`, `e2e/measure-desktop.mjs`), which led to colour tables for
  rasters. `e2e/rasters.mjs` is the eighteenth scenario. The M6
  specification is saved as specifications/m6-classical-vision.md.

## Next task

Milestone 6.5, [specifications/m6.5-deep-learning-inference.md](specifications/m6.5-deep-learning-inference.md),
on `claude/m6.5-deep-learning-inference` (draft PR; never merge without
the owner's explicit approval). Status per criterion: roadmap, Milestone
6.5 (all increments A–M done, then the completion work and the showcase
corrections; 3 partial criteria (67, 92, 95) with proposed deferrals
awaiting the owner, docs/m6.5-acceptance-review.md).

**State at the latest push (2026-12-11).**

- The real-world showcase's corrective directive is carried out:
  - D1–D6 are done;
  - G1, G2, G6, G8, G11 and G12 are done;
  - G3, G4, G5 and G9 are investigated
    (docs/m6.5-type-system-investigation.md);
  - G7 belongs to M11, G10 is an external limitation, and G13 is planned
    (docs/desktop.md).
- The tracking table is in docs/m6.5-acceptance-review.md, "Real-world
  showcase corrections".
- Each correction was verified independently by the showcase session (its
  `reports/verification/<commit>/`), D5 and the G12 fix in a2e0bfc.
- The roadmap's M6.5 rows were reconciled with the 25 commits after the
  M6.5-M review: those commits had not updated it.
- Final regression (row 98, at 2d3e143, Windows 11 x64):
  - every CLAUDE.md command;
  - the ONNX, OpenCV and combined builds;
  - `verify.mjs` 170/170;
  - frontend checks;
  - `pnpm e2e` (22 scenarios), `e2e:onnx` and `e2e:opencv`.

  It found three defects, all fixed:
  - the hybrid example's reading of a rejected fit (2d3e143);
  - `verify.mjs` resources after the checked preprocessing format
    (b760115);
  - the `inspection.mjs` click at 1/8 scale that had failed CI's
    `Desktop (windows-latest)` since a5c9c7e (91b66c4).
- CI (row 99): run 48874021806 on 91b66c4, all 14 jobs green. The Windows
  desktop job needed a second attempt: a one-off `hidpi.mjs` startup
  timeout. Watch for it to recur.
- The showcase session cross-checked 2d3e143 and the final head a43f8e1
  independently. Both were all green and identical
  (`reports/verification/a43f8e1/` on the showcase branch, c95916d).
- PR #6's description is current.
- The owner approved the deferrals of rows 67, 92 and 95 (to M8.5, M11
  and M8) and authorised merging PR #6 and PR #7 on 2026-12-11.
- CI run 48883841042 on 9a01d28: all 14 jobs green.
- Next: merge PR #6 (with a merge commit, keeping the history), then
  integrate PR #7, then prepare the M7 baseline. M7 implementation waits
  for its specification.

Done so far:
- M6 merged and its deferrals recorded as approved; the specification with
  the owner's 100 criteria, a proposed design (section 13) and the
  baseline (section 2).
- ONNX Runtime 1.32.0 acquisition (owner's go-ahead 2026-12-11):
  `native/onnxruntime/manifest.json` + `fetch.sh` + `env.sh`, verified on
  Windows x64 (docs/onnxruntime.md). Nothing loads it yet.
- **M6.5-A, typed tensors** (ADR 0046, docs/tensors.md, SDK 0.6.0):
  `ov_core::tensor` (`Value::Tensor`, `core.tensor`, 13 element types,
  typed `Arc<Vec<T>>` host buffers, checked views, opaque `DeviceTensor`,
  axis names, quantisation, image placement with source, `.npy` I/O,
  statistics); `ov_core::tensor_file` (`openvision.tensor` resource
  format, loader `core.tensor.load`); 37 `std.tensor.*` nodes
  (`crates/ov-std/src/tensor.rs`, kernels in `tensor_kernels.rs`);
  `examples/tensors` (suite added to CLAUDE.md and CI); CLI and MCP
  tests; `tensor_bench` in docs/benchmark-results.md. The desktop shows a
  one-line tensor summary (`formatTensor`); no desktop scenario yet.
- **M6.5-B, backend SDK** (ADR 0047, docs/inference.md, SDK 0.7.0):
  `ov_core::inference` (backend and session traits, `ModelArtifact` with a
  confined companion reader, `ModelSchema` input/output checks, discovery
  contained against panics); registry and `ExecContext::inference_backends`
  (the engine passes the plan's set on, as with overlays); new crate
  `ov-ai` (`openvision.ai`: `ai.model.load`, `ai.model.inspect`,
  `ai.tensor_map.*`, `ai.infer` with a 4-session cache per node, no device
  fallback); `example.reference` backend in the example extension (not a
  neural network); `ov backends`, `Catalog::backends`, MCP kind
  `backends`; `examples/inference` (suite in CLAUDE.md and CI).
- **M6.5-C, ONNX Runtime** (ADR 0048, docs/onnxruntime.md): crate `ov-onnx`
  (`openvision.onnx`), `ort` =2.0.0-rc.15 with `load-dynamic` behind the
  `runtime` feature (`--features onnx` on the applications); the library
  from `OV_ONNXRUNTIME`, `ORT_DYLIB_PATH` or beside the executable; CPU
  execution provider; external data read by OpenVision and handed over in
  memory; cancellation through `RunOptions::terminate`; a dependency-free
  protobuf reader and writer (`proto.rs`) and deterministic test models
  (`fixtures.rs`, `examples/make_fixtures.rs`); `examples/onnx-inference`;
  CI job `ONNX Runtime` on three platforms.
- **M6.5-D, model resources** (ADR 0049, SDK 0.8.0): `ov_core::checksum`
  (SHA-256), `ModelSchema::external_files`; `openvision.model`
  (`*.ovmodel.json`) registered by `openvision.ai` with `ai.model.describe`,
  `ai.model.open` (verified, held in memory, pinned by version and SHA-256)
  and `ai.model.info`; `model-schema-changed` in `ai.infer`; the agent tool
  `openvision.ai.model_function` (typed function as `EditCommand`s); `ov
  tool`; `examples/inference/import_model` and `use_model` with a committed
  resource.
- **M6.5-E, pre- and postprocessing** (ADR 0050): `std.image.letterbox`,
  `pad`, `center_crop` composing the image placement; `ai.boxes.convert`,
  `ai.nms`, `ai.boxes.to_frame`, `ai.points.to_frame`, `ai.grid.to_image`;
  spatial tests (`crates/ov-ai/tests/spatial.rs`); `examples/preprocessing`.
- **M6.5-F, classification and detection** (ADR 0051): `ai.classify`,
  `ai.detect`, `ai.class_score`, `ai.detection`, activations and score
  kinds; constructed ONNX models (`brightness_classifier`, `window_detector`
  in `ov_onnx::fixtures`, not trained) with `classify_brightness` and
  `detect_parts` examples.
- **M6.5-G, segmentation** (ADR 0052): `ai.segment.semantic`,
  `ai.segment.prototypes`, `ai.segment.instances`, `ai.instances.flatten`,
  `ai.instance`; a constructed segmenter (`brightness_segmenter`) and the
  `segment_parts` example through the M6 blob tools.
- **M6.5-H, anomaly detection** (ADR 0053): `ai.anomaly.standard_score`,
  `ai.anomaly.decode`; a constructed feature extractor (`cell_means`),
  reference statistics as tensor resources (`train_anomaly`), and
  `inspect_anomalies`.
- **M6.5-I, keypoints, embeddings, OCR** (ADR 0054): `ai.keypoints.decode`,
  `ai.embedding.*`, `ai.ocr.ctc_decode`; a constructed heatmap model
  (`keypoint_heatmaps`) with `locate_marks` (pose from two keypoints) and
  `match_parts` (nearest labelled embedding). OCR is checked only on
  hand-made scores.
- **M6.5-J, devices, precision, remote** (ADR 0055, SDK 0.9.0): device
  policies and observable fallback in `ai.infer`; `compare_precision`
  (f32 vs 8-bit activations); the remote contract
  (`ov_core::inference::remote`) over a loopback in the example
  extension. No accelerator verified (CPU-only runtime package).
- **M6.5-K, seeing AI results** (ADR 0056): overlays for `ai.detection`,
  `ai.instance` and `ai.keypoint`; `Tensor::window` (leading axes by
  index, statistics, ≤ 4096 elements) behind `Session::tensor_window`,
  the desktop's "Elements" toggle, MCP `inspect_tensor` (also over stdio)
  and `ov tensor`; e2e `inference.mjs`. Rows 83–87 and 89–91 partial:
  no desktop model manager, no dedicated result inspectors, histograms
  or feature maps, no dataset work for inference (row 88).

- **M6.5-L, hybrid demonstrations** (`examples/hybrid-ai`, README):
  A, a detector localises plates and one subgraph per detection measures
  them with Find Rectangle, a fixture and Find Circle (checked per plate
  against the generator in `crates/ov-cli/tests/hybrid.rs`, batch over
  `carriers.ovdata.json`); B, a segmenter's mask measured by the M6 blob
  tools and OpenCV contours in one workflow (`--features opencv,onnx`,
  local only: no CI job builds both). Rows 5–7, 93 and 94 done headless.

- **M6.5-M, benchmarks and acceptance**: `examples/onnx-inference/benchmark.mjs`
  and its tables in docs/benchmark-results.md ("Inference (M6.5-M)",
  Windows, constructed models); the measurements made
  `ai.segment.semantic` 5–6× faster (contiguous buffers read directly).
  docs/inference-accuracy.md (row 96); a diagnostic-level equality test
  on the hybrid workflow; docs/m6.5-acceptance-review.md with 18 proposed
  deferrals.

Next, in order:
1. The owner decides the 18 proposed deferrals of
   docs/m6.5-acceptance-review.md and whether to merge PR #6 (needs
   explicit approval).
2. Then M7 (calibration) per the roadmap, or the M6.5 follow-ups the
   owner keeps (desktop model manager, result inspectors, an ONNX e2e
   scenario, a decoder node in the example extension).

Unresolved for M6.5: GlobalAveragePool gives a wrong mean on macOS arm64
with ONNX Runtime 1.32.0 (found in CI; ReduceMean is right). The
classifier example now uses ReduceMean; see `docs/onnxruntime.md`, known
issues; CI run 48767695066 on bd3422e confirmed the macOS ONNX job green. Also: `ort` is still a release candidate (built against
API 24, loads 1.32.0 fine); it cannot report the exact ONNX Runtime
version without `unsafe`, so the backend reports "≥ 1.24" and the build
commit. No Python on the development machine: ONNX test graphs are
written by `ov_onnx::fixtures`; trained task models need another source
(M6.5-F to I).

### Milestone 6 (merged): record of the work

- **M6-A.** OpenCV strategy (ADR 0034: `opencv` crate 0.102, OpenCV
  4.14.0 from a pinned vcpkg manifest, optional `native`/`opencv`
  features); `ov-opencv` always loaded; Canny; `examples/opencv-edges`
  through CLI, MCP and desktop. Missing extensions and capabilities
  (ADR 0035, workflow format 5 with `requires`): structured diagnostics
  (`capability-unavailable`, `extension-missing`), placeholders in the
  desktop, nodes saved unchanged; generic (the example extension declares
  an unavailable `example-accelerator`). `e2e/opencv.mjs` runs in both
  builds (`OV_E2E_EXPECT`). Packaging and runtime dependencies:
  docs/native-dependencies.md (dumpbin results).
- **M6-B.** Formats `gray16` and `gray32s` (ADR 0036,
  docs/image-interoperability.md); `ov_opencv::interop` (`lend`,
  `lend_pointwise`, `image_from_mat`), measured by `interop_bench`.
- **M6-C.** Inventory (`examples/inventory.rs`,
  `inventory/opencv-4.14.0.json`), generator (`tools/codegen.rs`,
  ADR 0037, docs/opencv-node-generation.md), SDK `advanced` and `range`
  inputs (engine code `value-out-of-range`, inspector "Advanced"
  section), 12 generated nodes (filters, thresholds, morphology, Sobel,
  Laplacian, histogram equalisation) with generated tests,
  docs/opencv-coverage.md (generated).
- **CI.** OpenCV jobs on Windows (LLVM 23.1.7 archive checked by SHA-256,
  OpenCV build cached; e2e in both builds), Linux and macOS (vcpkg static,
  tests, example, `ldd`/`otool -L`, desktop compiled, no graphical run).
  CI run 48512470659 on `e34b72a`: every OpenCV job green on ubuntu,
  macos and windows (libclang discovery and the native cache verified).
  Later pushes have not been checked here (never wait on CI): read the
  latest run on the branch first.
- **M6-D (complete for the listed families, still partial overall).**
  Generated arithmetic, colour, filters, Otsu, triangle threshold,
  Scharr, gradient magnitude/direction, mean/stddev, norm,
  multiply/divide/transpose, resize, rotate and pyramids. Custom adapters:
  - DFT/inverse DFT, spectrum magnitude and frequency filter (two gray32f
    fields in frame `frequency`; complex data never becomes 8-bit);
  - split/merge;
  - HSV/HLS/Lab/YCrCb (gray32f fields);
  - affine and perspective warps;
  - `std.affine2d`/`std.homography` in Rust (docs/projective.md).
  Rows 20–26 stay partial for operations not yet covered.
- **M6-E.** ADR 0038 and docs/segmentation.md:
  - label images, `std.blob`/`std.contour`, Blob Analysis, OpenCV
    connected components and 13 contour nodes;
  - `std.segment.markers`; watershed, flood fill and GrabCut (seeded and
    deterministic, iterations with cancellation, pixel limit), convexity
    defects (`src/regions.rs`, `tests/regions.rs`);
  - the `multi-component` example and `e2e/segmentation.mjs`.
  Results draw through the shared raster and blob overlays, with
  placement kept (tested).
- **Compact geometry** investigated (`ov-cli/examples/geometry_bench.rs`):
  about 285 against 16 bytes per vertex, 100–300× packed time. ADR 0039
  defers it to M9 because it changes the public `ListValue` API.
- **M6-F (first parts).** calib3d, features2d, flann and video are now
  bound and linked (env.sh; inventory regenerated; the coverage report
  lists classes).
  - **Features (ADR 0040, docs/features.md):** `std.keypoint`,
    `std.descriptors` (meaning plus an image matrix), `std.feature_match`
    and `std.registration`. Rust: `std.features.match` (exact; ratio,
    cross-check, kNN, limit) and `estimate_transform` (seeded RANSAC to
    homography). OpenCV: ORB, SIFT, AKAZE, BRISK, FAST, GFTT corners,
    phase correlation and ECC, all tested against ground truth.
  - **Patterns (ADR 0041, docs/pattern-matching.md):**
    `std.pattern.train` makes a `std.pattern_model` (checksum, model
    frame). `opencv.imgproc.find_pattern` searches a bounded angle/scale
    grid with masked NCC, NMS and subpixel refinement. Its pose builds a
    fixture.
  - **Pyramid search:** coarse to fine; input `levels`, -1 automatic and
    0 exhaustive. The canvas keeps the origin's subpixel phase across
    poses. Measured in `examples/pattern_bench.rs` (release, Windows):
    - 73 ms against 1 626 ms exhaustive at the example size;
    - 4K narrow search: 99 ms;
    - 4K full turn: 3.8 s (652 ms with 3 levels).
    Recorded in docs/benchmark-results.md.
  - **Model files:** `*.ovpattern.json` with a template and mask PNG and a
    checksum. `ov pattern save` writes them; `std.pattern.load` reads
    them (codes pattern-not-found, invalid-pattern-file,
    checksum-mismatch).
  - **FLANN:** `opencv.flann.match` (KD-tree for float descriptors, LSH
    for binary ones). It is deterministic through its `seed` and finds
    the same 400 of 400 partners as exact matching.
  - **Geometric matcher (row 38):** OpenCV's generalized Hough (Guil) was
    evaluated (`examples/geometric_eval.rs`) and not adopted:
    - quantised to 3°;
    - nothing found under occlusion;
    - a distractor taken in clutter.
    It is excluded in coverage.json.
  - **Edge matcher (row 38 done):** `std.pattern.find_shape` in ov-std
    (no OpenCV): gradient-direction features, Same/Any polarity, coarse to
    fine with its coarse level on std threads (deterministic join),
    least-squares subpixel fit, evidence and an outcome; Pose only for one
    clear match; `std.pattern.assess` gives the same for any matcher's list.
    Example `edge_localization` (11 cases, CI). Evaluated with
    `examples/matcher_eval.rs` (16 conditions × 8 random poses, three
    sizes): docs/pattern-matching.md. Known limit: heavy occlusion of the
    part's distinctive end (NCC better there).
  - **Industrial localisation example**
    (`examples/industrial-localization`, ground truth in its README):
    - 10-case suite;
    - CLI and MCP tests;
    - desktop scenario `apps/desktop/e2e/localization.mjs` (not in
      `pnpm e2e`; needs a build with OpenCV and `ov` with OpenCV),
      37 checks passed on Windows. It covers training, dragging the
      training region, retraining, saving the workflow and the model
      file, localisation equal to `ov run --json`, the match overlay,
      reopening with "Use a saved file", and the cross-view check below.
      CI runs it with `pnpm e2e:opencv` in the Windows OpenCV job (green
      on `d5512c2`, run 48548880767).
  - **Persistent resources (ADR 0042):** a type's extension registers a
    file format (codec, version, suffix, bound, loader node; SDK 0.5.0);
    `ov_engine::export_resource`/`import_resource` do the file work
    (no silent overwrite, atomic renames, bounds, read-back
    verification). `ov resource export|inspect|formats`, MCP
    `export_resource`/`inspect_resource`/`reference_resource`,
    desktop "Save as file" and "Use a saved file". Pattern models and
    the example extension's tolerances use it.
  - **Two views:** a pattern match is a pose with its source; a model
    places its frame in the training image. `relate_images` relates
    images of different acquisitions and frames through such a pose
    (`placed`), or reports `ambiguous-placement` with the candidates
    when matches disagree; `through` (MCP) or the comparison pane's
    *Relate the images through* chooses one.
    `examples/industrial-localization/inspect_matches.ovflow.json` with
    `two_brackets.pgm`.

Next:
- **M6-F rest (all partial, recorded in their rows):**
  - feature-match correspondences across two views (row 32);
  - an automatic level count that considers image size;
  - host-provided models as resources (ADR 0041).
- **M6-G done so far (headless, Windows):** calipers and edge pairs
  (docs/calipers.md, `caliper_eval`), robust fitting (docs/fitting.md),
  Find Line/Circle/Ellipse/Rectangle (`find.rs`). Roadmap rows 41, 42,
  44–50 done (headless).
- **Diagnostic plots (row 43 done, ADR 0043):** `register_plot` in the
  SDK, `Session::output_plot`, desktop `PlotView` linked to the image
  (`plotFocus`), MCP `plot_output`; caliper profiles with every
  candidate's status; the find tools output one profile per caliper; the
  example extension plots its dimension report.
- **M6-G demonstration:** `examples/precision-measurement` (8 cases,
  ground truth, CLI suite in CI, MCP test, desktop scenario
  `e2e/measurement.mjs`, 21 checks on Windows with the profile plots).
- **Hole-diameter bias fixed:** radial calipers bend to the expected
  outline (docs/fitting.md "Diameter bias", `examples/circle_bias.rs`);
  the example's holes now within 0.01 px.
- **Compact-geometry gate done:** `geometry_gate` met ADR 0039's trigger;
  packed `ListValue` storage implemented (ADR 0039 amendment). Profiles of
  the find tools (≈30 % of precision-measurement runs) wait for
  diagnostic levels (M6-H item 14).
- **Find-tool cases verified** (docs/fitting.md table, 7 new tests). Open:
  no plausibility check of a find result against the expected shape.
- **M6-H golden-image comparison done:** `std.inspect.golden`
  (docs/inspection-tools.md).
- **Surface, gaps, bead done:** `std.inspect.surface`, `gaps`, `bead`
  (docs/inspection-tools.md); caliper pair rules shared (`choose_pair`,
  `probe_pair`).
- **Presence and code reading done:** `std.inspect.presence`; extension
  `openvision.codes` (`crates/ov-codes`, rxing; ADR 0044,
  docs/code-reading.md), loaded by CLI, MCP and desktop.
- **Diagnostic levels done** (ADR 0045); inspector tags diagnostic
  outputs.
- **Industrial demonstration done:** `examples/industrial-inspection`
  (12 images, 13 cases, dataset, in CI; uses `ov-codes`, the extension
  proof of row 60), `inspection_bench` at three sizes (benchmark-results.md).
- **M6-I review:** [m6-acceptance-review.md](m6-acceptance-review.md):
  status of the 80 criteria (done, done headless or synthetic, partial with
  what each lacks), OpenCV coverage counts, final verification. Desktop
  scenario `e2e/inspection.mjs` for the demonstration (in `pnpm e2e` and
  CI).
- **M6-I final acceptance (2026-12-10):** diagnostic outputs that are read
  are always filled (ADR 0045 amendment, `omitted_diagnostics`); surface
  inspection and code reading restricted to their regions (4K run 474 →
  210 ms, 294 → 74 MiB); new OpenCV nodes (border, DCT, Luv/XYZ/YUV,
  min/max locations, channel statistics, threshold in a mask, LUT, white
  balance, colour distance); MCP tests from an empty document, by features
  and a fixture from a registration; zone raster in `e2e/inspection.mjs`;
  `features_bench`. M6.5 renamed "Deep Learning and AI Inference" with its
  direction in product-vision.md and later-milestones.md (not started).
  Review: 55 done, 10 done headless, 2 done synthetic, 13 partial with a
  deferral proposal each — they need the owner's approval
  (m6-acceptance-review.md, "The partial criteria").
- **Final verification (2026-12-10, Windows):** workspace 754, OpenCV
  547 (ov-opencv 323), frontend 297, all 21 e2e scenarios (578 checks),
  both OpenCV scenarios (44), every suite; CI green on `d4bfcbe`; the run
  on the final head is in PR #5. Known issue: one `components.mjs` start-up
  timeout on a CI runner (6ac2f69), not reproduced.
- **Next:** the owner's milestone review of PR #5 and a decision on the
  13 proposed deferrals. M6.5 is not started.
- **Known limit:** the pattern angle refinement is weaker when the scale
  is searched too (1.36° on a 2° grid).

Native toolchain on the development machine (installed 2026-12-10 with the
owner's approval): LLVM 23.1.7, CMake 4.4.4, vcpkg at `C:/Users/birli/vcpkg`
(baseline c36b16e), OpenCV installed to
`C:/Users/birli/vcpkg/installed-openvision`. Builds with OpenCV: `. native/opencv/env.sh` first (docs/opencv.md).

Smaller M5 gaps recorded in their rows, not criteria of their own:
removing a polygon vertex in the image (19), layer purposes and presets
(12–14), importing a function from another workflow (44), ROI
synchronisation across panes (9, optional), a calibrated measurement driven
in the built app (24, covered headless and in vitest), GPU compositing and a
release build of the application not measured (53), macOS untested in use
(54).

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` run on Windows CI only. Rows verified only on Linux say so.

Windows 11 development machine (2026-12-09): everything, including
`--workspace`, the six example suites and all e2e scenarios (14 since `hidpi.mjs`), passed
locally at each pushed commit of 2026-12-09.

## Unresolved issues

- **macOS:** resolved 2026-12-11. CI run 48874021806 runs ONNX Runtime
  1.30.1 on macOS arm64; the pooling self-check passes, and the tests and
  suites pass. docs/onnxruntime.md and `package.mjs` said otherwise and
  were corrected. No macOS package exists (it is neither implemented nor
  verified), and Intel Macs are not covered.
- Counts in outcome batches: `counts.accepted`/`rejected` are verdict
  counts and stay 0 by outcome (documented, showcase D6 follow-up).
- Area semantics (ADR 0061), resolved at the M6.5 acceptance:
  - `contour_area`, `perimeter` and `circularity` are defined on the walk
    through boundary pixel centres, and are correct in every case tested;
  - their descriptions now say so;
  - docs/segmentation.md, "Area quantities", separates the six areas.

  A cell-boundary area and calibrated areas are planned for M7.

- No person has reviewed the screenshots of the e2e scenarios (CI artifact
  `e2e-screenshots`): artifact downloads are blocked by the container's
  network policy. image-viewer.md describes how to review the viewer by eye.
  Rendering checks so far are automatic (canvas pixels).
- E2E practice (user's request, 2026-12-09): run only the scenarios a change
  touches; the full `pnpm e2e` once before the final milestone review.
- `hidpi.mjs` readout steps were flaky (a pointer move to the position the
  pointer already had fires no event); fixed by arriving from nearby, 3/3
  since. `vision-studio.mjs` now waits for each layer toggle to apply.
- Native HiDPI is verified on one Windows machine (ratio 2); CI runners
  report their own ratio (likely 1).
- Twice in about eight local runs the DevTools connection closed in the
  middle of a scenario (code 1006): once in `hidpi.mjs` (then a hang, now
  an error), once in `roi-editing.mjs` during a full `pnpm e2e`; both passed
  on rerun (roi-editing five times alone). Cause unknown; `roi-editing.mjs`
  now reports whether the application was still running.
- Screenshots 70–76 and 80–81 were looked at by Claude on the Windows
  machine (not by a person). The two layout faults seen in 70–76 are fixed.
- macOS is untested; the Tauri shell does not build in the Linux container.
- OpenCV region-of-interest views leak row padding into neighbourhood
  operations (found by generated tests, 2026-12-10): `lend` copies padded
  rows; `lend_pointwise` keeps the view only for pointwise operations.
- The OpenCV inventory covers the bound modules (core, imgproc) only.
- Point lists built by std are packed (ADR 0039 amendment); OpenCV
  adapters and literals still build items.
- Found by the new scenarios and fixed (2026-12-09): automatic
  recomputation never turned on in the desktop (`host-resources` blocked
  every workflow; removed, see editing-session.md); `foreground-ratio.mjs`
  expected format version 3 after the bump to 4 (CI runs 48380869305 and
  48383934476 failed there; it now reads the version from the example).
- CI run 48370443775 on `8cbc780`: `roi-editing.mjs` timed out waiting for
  the five nodes (0 checks) — a start-up flake; the next run passed.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
- `compare.mjs` timed out in CI waiting for the main pane to zoom while two
  panes are linked (runs 48414602234 on `db8ed9e`, 48417228286 on
  `a457174`, 48421753652 on `dd1935a`; windows-latest). The added
  diagnostics showed the cause: the pane's canvas was topmost at the
  point and received no wheel event, three times in a row, also higher in
  the pane, while moves and clicks there arrive. The runner's real window
  is smaller than the emulated 1440×900 page and the browser drops wheel
  events outside it. When no wheel arrives, the scenario now zooms with the
  pane's *Zoom in* button and says so; locally the wheel is used. In run
  48427284593 on `e144da9` that button did not zoom either: most likely its
  click also fell outside the real window (the narrow pane's controls sit at
  x ≈ 1080–1440; nothing showed input arriving there). Unproven: if it
  recurs, read the view log the probe now keeps (`viewLog`, printed on
  failure); fitting the emulated viewport to the real window would remove
  the cause. Green on `baa16ca` (run 48428963440).
  `cancel-and-conflict.mjs` once timed
  out at start waiting 10 s for the first node (same run); it now waits
  30 s like `compare.mjs`.
