# Milestones after 4.5: specification outline

These are plans, not commitments; each gets a full specification before its
first increment starts. Status is in the [roadmap](../roadmap.md#later-milestones).
Milestone numbers are product milestones; the increments inside a
milestone (M4.1–M4.8 and M4.V inside Milestone 4, M4.5.1–M4.5.7 inside
4.5) are not milestones of their own.

The capability areas below were added to the product vision on 2026-12-09
([product-vision.md](../product-vision.md)). Wherever practical they reuse
what exists: geometry, coordinate frames, fixtures, ROIs and overlays (M4)
are also the substrate of annotation; nodes, subgraphs and the catalog are
also the substrate of reusable libraries and of AI inference; the
application services that agents use (M4.5) are also the services the
embedded assistant will use.

## 5 — professional viewer, overlay tooling, debugging, dataset playback

- **Professional overlay system.** Overlays stay non-destructive data
  beside the pixels (ADR 0025). Adds: overlay construction nodes (a
  workflow builds the overlays it wants to show); contours, masks and
  heatmaps as primitives; measurement annotations (value, unit, tolerance
  state); conditional styling (by validity, by pass/fail, by value);
  layers with order, visibility, grouping and opacity; selection and hit
  testing in the viewer; extension-defined primitives and renderers;
  categories for development, diagnostic and production overlays; overlay
  retrieval and manipulation through the application services (agents
  included).
- **Debugging:** breakpoints and stepping over the existing trace and
  nested-run model.
- **Basic dataset playback:** browse a folder or list of images and run the
  workflow on each, without the dataset model of M8.

## 6 — classical computer vision and OpenCV

Filtering, morphology, edges, contours, blobs, pattern matching, code
reading and classical OCR as ordinary nodes, with OpenCV (or alternatives)
behind extension boundaries; licences checked per dependency.

## 6.5 — Deep Learning and AI Inference

Renamed 2026-12-10 (was "portable AI inference"). Edge deployment is one
important place inference runs, not a limit on the architecture. Direction
only: M6.5 is not started and gets its own specification.

- **Where inference runs.** Local CPU, local GPU, industrial PCs,
  high-performance workstations, embedded accelerators, dedicated
  inference servers, remote inference backends, cloud inference where
  explicitly configured, and backends provided by extensions. Local,
  offline execution stays a first-class requirement: a workflow that runs
  offline today keeps running offline. Remote execution is optional and
  needs explicit permission for the network, for sending data and for
  credentials (host resources, never names inside the workflow: the
  resource rule of CLAUDE.md).
- **Backends behind an extension contract.** Workflow semantics name a
  task and a model, not a runtime: the same node runs on ONNX Runtime, a
  pure-Rust runtime, a vendor accelerator or a remote server, chosen by the
  host. No backend is special-cased in the engine (invariant 2).
- **Types.** Typed tensors and numerical arrays (element type, shape,
  layout) as ordinary types, distinct from images, masks, label maps and
  scalar fields (as the M6 image interoperability already keeps them).
- **Model resources.** Models as persistent resources (ADR 0042): identity,
  version, checksum, compatibility (input and output signatures, opset or
  runtime requirements), pre- and postprocessing specifications, licence,
  training dataset references.
- **Tasks as ordinary nodes:** preprocessing, postprocessing,
  classification, object and oriented detection, semantic and instance
  segmentation, anomaly-model inference, keypoint and pose estimation,
  embeddings, deep-learning OCR, and arbitrary custom model inputs and
  outputs.
- **Shared representations.** Results reuse what classical vision already
  produces: images, masks, label maps, scalar fields (anomaly maps),
  contours, geometry in coordinate frames, component poses, inspection
  findings, measurements, application-defined outcomes, overlays and
  diagnostics (with diagnostic levels, ADR 0045). A detection is M4
  geometry in a frame; a segmentation is an `std.segment`-style mask or
  label image (ADR 0038). Hybrid workflows mix them freely.
- **Not in M6.5:** training, fine-tuning, active learning and full
  annotation workflows (M8 and M8.5); the embedded LLM engineering
  assistant (M9.5).

## 7 — calibration and precision metrology

Target detection, calibration optimisation, lens distortion, calibration
uncertainty, wizards; sub-pixel edge and shape measurement. Builds on M4
frames, transforms and `std.calibration` (uniform pixel size in M4).

Starting baseline and the owner's points of attention:
[../m7-baseline.md](../m7-baseline.md).

Carried forward (approved deferrals and open questions):

- M6 deferrals 22 (filters needing the Matrix type), 26 (remap, for
  undistortion) and 29 (blob measurements in physical units).
- M6 deferrals 17 and 20: a Matrix type, separate from images, with
  matrix multiply, determinant, inverse, solve, eigenvalues, SVD and
  covariance (calibration is its first user).
- Geometry area semantics (ADR 0061, docs/segmentation.md "Area
  quantities"): calibrated physical areas of blobs, and a compatible
  cell-boundary area beside the pixel-centre `contour_area`, without
  changing an existing value.
- Measurement validity and uncertainty: physical blob and find-tool
  measurements carry the validity rules of D4 (docs/fitting.md) and gain
  uncertainty and calibration traceability.

Outcome: [../m7-acceptance-review.md](../m7-acceptance-review.md). Left for later:
reference photographs with independently measured dimensions, gauge studies
(M8), the experiments of
[../physical-validation-protocol.md](../physical-validation-protocol.md)
(criteria 93 and 94, approved deferral, no later than M12), stereo and hand-eye calibration (with industrial cameras, M12),
Float64 pixel formats and the guided filter (when needed).

## 8 — dataset management, annotation and scientific validation

- **Datasets:** project manifest; browsing and playback; image and video
  import; camera acquisition into datasets; metadata, tags, collections;
  immutable dataset versions; training, validation and test partitions;
  data quality checks; import and export of common formats (COCO, YOLO,
  Pascal VOC, CVAT, Label Studio …, chosen by demand).
- **Annotation:** classification labels; bounding boxes and rotated boxes;
  polygons; semantic and instance masks; keypoints and poses; numerical
  measurement ground truth; OCR transcription; anomaly regions; ignore
  regions; extension-defined annotation types. Annotations are M4 geometry
  in named frames, drawn and edited with the overlay and handle system.
  Review and approval states.
- **Labelling assistance:** automatic labelling by running existing
  workflows; propagation between similar images.
- **Scientific validation:** dataset-driven validation with
  classification and measurement statistics, image and geometry
  assertions, reports.
- **Dataset Quality and Bias workspace** (added after the M6.5 real-world
  showcase). On VisA PCB1 the board's orientation alone predicted the
  label, with a balanced accuracy of 0.85 and no defect evidence. A dataset
  can teach a shortcut that no metric of the model reveals. The workspace
  must:
  - compute, per label and per partition, the distributions of
    acquisition properties: image size, mean and spread of intensity,
    sharpness, pose and scale of the localised part, and its position in
    the frame. The properties are measured by ordinary workflows, so an
    application adds its own;
  - give, for each property, how well it alone predicts the label (a
    one-feature classifier's balanced accuracy, with a confidence
    interval from the sample count), and flag those above a threshold as
    possible confounders;
  - show near-duplicates across partitions, label disagreements between
    annotators, and classes or partitions too small for the claimed
    statistics (with a warning for tuning sets below a stated size);
  - report as an artefact that a validation report links to: a model's
    results are shown next to the confounders of the data it was
    evaluated on;
  - expose all of it through the same operations to the CLI, MCP and the
    desktop. Nothing here changes a label: a person decides.

Carried forward to M8:

- Measurement ground truth: a dataset sample can hold reference values with
  unit and uncertainty, and a batch compare them with `calib.*_result`
  records. Gauge studies (parts × operators × repeats) build on
  `calib.repeatability.*`. Observations of the Calibration Studio show how a
  correction by a person keeps what was found and why.
- Approved M6.5 deferral (criterion 95): comprehensive validation of
  industrial anomaly inspection. This covers larger annotated datasets,
  controlled evaluation partitions, scientific evaluation, confidence
  intervals, bias analysis and acceptance criteria. M6.5's VisA and
  hybrid demonstrations are the starting evidence.
- Showcase G13: a maximised viewer inside the window, then a detached
  viewer window (docs/desktop.md), needed by annotation.

## 8.5 — model training, anomaly detection, AI-assisted labelling, active learning

- Training runs in **separate training workers** (typically Python), never
  inside the Rust production runtime; the platform orchestrates them and
  records their inputs and outputs.
- **Integrations rather than re-implementation:** open-source training
  frameworks and Anomalib for anomaly detection (PatchCore, PaDiM,
  EfficientAD, FastFlow and others as they prove useful).
- Transfer learning, experiment tracking and monitoring, checkpoints,
  evaluation and comparison, export, quantisation, hardware-specific
  optimisation, model benchmarking, production approval, controlled
  retraining, drift detection.
- AI-assisted labelling and active learning over the M8 datasets.
- Approved M6.5 deferral (criterion 67): further trained industrial
  anomaly-model families (PatchCore, PaDiM, EfficientAD, FastFlow and
  others) with their training, preparation and export. M6.5's anomaly
  inference (reference statistics, pretrained features, anomaly maps,
  region analysis) is the runtime these models plug into. The showcase's
  G10 (no licensed industrial detector or segmenter, no training) lands
  here too.

## 9 — advanced benchmarking, robustness and parameter optimisation

Throughput and jitter, memory and allocation tracking, robustness studies
(perturbations, repeatability, reproducibility), parameter optimisation
against a dataset, regression baselines.

Technical foundations of the engineering environment (added 2026-12-13,
[m9.25-integrated-engineering-experience.md](m9.25-integrated-engineering-experience.md)). M9 makes them work without a screen, with CLI, MCP and headless
tests; M9.25 gives them their place in the workbench:

- identities and an index of the resources of a project: who uses what, found
  without loading the resources;
- experiments beside a workflow: a base revision, temporary overrides, what
  was run and what came of it, and promotion that notices a changed base;
- execution of a part of a workflow again after a change, and what of the
  earlier run stays valid (purity, effects and state decide);
- previews as requests with a level (exact, approximate, part of the
  workflow), a budget and an identity, of which only the newest counts;
- recorded runs with a retention policy, looked at again without executing
  anything; conditional breakpoints in the existing expression language;
- one contract for long-running work: states, progress, cancellation that is
  asked for and confirmed, results, limits for how much runs at once;
- measured costs of all of it.

Performance of the interface (added 2026-12-13,
[m9.25-ui-ux-product-experience.md](m9.25-ui-ux-product-experience.md), sections 4 and 83 to 88). Measured
on described hardware and workloads, as p50, p95 and the worst stall and not as
an average, and improved where it is bad, before the redesign builds on it:

- drawing of the graph (hundreds of nodes, a thousand where practical), of the
  viewer and of long lists; time from pointer to picture; dropped frames and
  long tasks;
- what a local movement causes to be computed again, and what crosses between
  backend and interface for it; large images and masks (4096 × 3000) without
  sending them whole for every movement;
- whether the interface stays usable while inference, an evaluation or a
  training runs; cancellation; memory after hours.

The owner calls M9 *Performance and Execution Optimization*; the older title
above stays until its specification is written, which covers both. M9 has no full
specification yet; it gets one before its first increment and takes all of this
in.

## 9.25 — professional UI/UX and the integrated engineering experience

The redesigned workbench, between M9 and M9.5. Two documents belong to it:

- [m9.25-ui-ux-product-experience.md](m9.25-ui-ux-product-experience.md): audit,
  design alternatives, design and motion system, workbench, commands, graph,
  viewer, annotation, inspectors, studios, accessibility, tests with people.
  150 criteria. What holds for every change until then:
  [../ux/README.md](../ux/README.md);
- the supplement
  [m9.25-integrated-engineering-experience.md](m9.25-integrated-engineering-experience.md): projects,
  comparison of versions and Git, debugging, scratchpads, dragging between
  workspaces, live previews, background tasks, learning. 120 criteria of its
  own.

## 9.4 — live workflow and integrated dataset

Between M9.25 and M9.5 (the owner's decision of 2026-12-21):
[m9.4-live-workflow-and-dataset.md](m9.4-live-workflow-and-dataset.md), written
by the implementer, reviewed by the owner and begun on 2026-12-22. The
graph shows what a change does, on the picture in view and over a dataset,
before it is made; a workflow is opened with a dataset and its labels; a model
is taught from what a node gives; the tabs of the Dataset Studio follow the
work, with every option they have. Its foundations are headless first:
the difference of two runs, a sweep, the open document over a dataset, the
stand-in for a node, training data from a node output. In the window the
Dataset Studio's Set up, Label and Check come first.

## 9.5 — embedded multimodal AI engineering assistant

A provider-neutral model interface with providers as extensions; a
proposal workflow in the desktop (reviewed, applied as one undoable
batch); the assistant uses the same application services and tools as
external agents (M4.5), with permissions, approval and audit. Never
required: the platform works fully without a model.

It stands on M9 and M9.25: the index of a project, comparison by meaning,
experiments and their promotion by a person, recorded runs, tasks, and the
local documentation, which explains without a model, too.

## 10 — optimised standalone runtime and model packaging

A serialisable plan and a standalone runtime without the editor; packaging
of workflows with their models, calibration and extensions; async nodes,
event-driven and streaming execution.

## 11 — dynamic extension loading, isolation and reusable libraries

- **Open extension modes:** C ABI plugins, WebAssembly, external-process
  extensions, Python; frontend extension points; an extension registry
  with declared dependencies (M4 extensions already declare `requires`).
  Isolation of untrusted code (today all extensions are trusted, statically
  linked, in-process).
- **Reusable visual function libraries:** visual node groups; reusable
  subgraphs and typed functions across workflows and projects; workflow
  templates; versioned components with dependency management; private
  company libraries; import and export; packaging visual functions as
  extensions; independent tests and benchmarks per function; discovery and
  reuse by agents through the catalog.
- **More of an extension than nodes** (from the M9.25 supplement): resource
  types, tools of the debugger, previews and learning content contributed by
  extensions; dependencies between projects and shared, versioned libraries.
- Approved M6.5 deferral (criterion 92): an independent inference-related
  extension, loaded dynamically, with its own overlays and inspector
  contributions, through the public backend contracts. The engine stays
  free of runtime- and model-specific code.
- Workflow language gaps found by the real-world showcase
  (docs/m6.5-type-system-investigation.md):
  - G7: function libraries across files;
  - G9: per-file structure types;
  - G3: explicit capture of configuration variables in subgraphs;
  - G4: implicit `T → optional<T>` at concrete targets;
  - G5: `type_args` filled from the connection.

  G4 and G5 are small, with no format change, and may be taken earlier.
  Each needs an ADR.

## 12 onward — industrial integration and production

Due no later than M12: the physical validation deferred from M7
([../physical-validation-protocol.md](../physical-validation-protocol.md)).

Industrial cameras (GenICam and vendor SDKs), PLC and fieldbus
communication, robots, recipes, HMI, production deployment with release
gates, advanced acceleration (GPU, NPU, FPGA). Enterprise deployment and traceability
(M16) extends the projects of M9.25: rules of an organisation, approval by
several people, remote execution, history of deployments, audit. Agents get no access to
hardware or deployment unless a later permission class explicitly allows
it.

## 17 — training on a graphics card, owed by M8.5

Deferred with the owner's approval on 2026-12-13 (criterion 77 of
[M8.5](../m8.5-acceptance-review.md)); earlier if suitable hardware is there. No
paid computer, account or driver is covered by that approval. To be shown on a
real device:

- weights really change there, and tensors really lie there;
- the same training on processor and card, compared number by number;
- mixed precision where the device has it;
- memory of the device and throughput;
- cancelling, writing a checkpoint, going on from it;
- export, and inference with the exported file here;
- a training with representative real pictures.

Until then it stays as it is: a strict request without a device is refused and
never falls back to the processor, and nothing is claimed.
