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

## 6.5 — portable AI inference, tensors and model management

- **Typed tensors** (element type, shape, layout) and tensor operations as
  types and nodes of the ordinary type system.
- **Extensible inference backends** behind an extension contract; ONNX
  first (e.g. ONNX Runtime or a pure-Rust runtime, chosen by licence and
  portability). CPU first; GPU and accelerators later (M12+).
- **Tasks as ordinary nodes:** classification, object detection, oriented
  detection, semantic and instance segmentation, anomaly detection,
  keypoints, pose, deep-learning OCR, embeddings and similarity search,
  custom networks. Results are typed values (boxes and polygons are M4
  geometry in a frame), so hybrid workflows combine inference with
  fixtures, metrology and decision logic.
- **Model management (registry part):** versioned models with metadata,
  checksums, pre- and postprocessing specifications, licence, training
  dataset references; fully local and offline in production.

## 7 — calibration and precision metrology

Target detection, calibration optimisation, lens distortion, calibration
uncertainty, wizards; sub-pixel edge and shape measurement. Builds on M4
frames, transforms and `std.calibration` (uniform pixel size in M4).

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

## 9 — advanced benchmarking, robustness and parameter optimisation

Throughput and jitter, memory and allocation tracking, robustness studies
(perturbations, repeatability, reproducibility), parameter optimisation
against a dataset, regression baselines.

## 9.5 — embedded multimodal AI engineering assistant

A provider-neutral model interface with providers as extensions; a
proposal workflow in the desktop (reviewed, applied as one undoable
batch); the assistant uses the same application services and tools as
external agents (M4.5), with permissions, approval and audit. Never
required: the platform works fully without a model.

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

## 12 onward — industrial integration and production

Industrial cameras (GenICam and vendor SDKs), PLC and fieldbus
communication, robots, recipes, HMI, production deployment with release
gates, advanced acceleration (GPU, NPU, FPGA). Agents get no access to
hardware or deployment unless a later permission class explicitly allows
it.
