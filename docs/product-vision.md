# Product vision

OpenVision aims to be a complete, open industrial machine vision platform: a
visual programming IDE, a headless execution engine, an industrial integration
layer and a software engineering environment for vision applications.

## Who it is for

- Vision and automation engineers building inspection, measurement and
  guidance applications.
- Developers who need to extend the platform with their own algorithms,
  devices and protocols.
- Teams that treat vision applications as software: version control, review,
  automated tests, CI and reproducible deployment.
- AI agents acting for any of the above, through structured tools rather
  than the graphical interface.

## Principles

1. **Never limited by the original developers.** Anything missing can be added
   through public extension contracts without forking the core.
2. **One engine everywhere.** The editor, the CLI and the production runtime
   execute workflows with the same engine.
3. **The engine is headless.** No GUI is needed to validate, run, test or
   benchmark a workflow.
4. **Strong, extensible typing.** Connections are type checked; extensions add
   types.
5. **Space and units are architecture.** Coordinate frames, calibration and
   physical units are part of the data model, not UI conventions.
6. **Testing and measurement are product features.** Validation against
   datasets, regression tests and benchmarks are built into the engine.
7. **Open, text-based projects.** Human-readable, versioned, Git-friendly
   files. No opaque binary project formats. Fully offline.
8. **Verified, not theoretical, extensibility.** Every extension contract is
   proven by a working example and automated tests.
9. **AI-native by architecture, independent of AI.** Engineers, developers
   and AI agents operate the platform through the same backend services,
   with the same validation and the same engine. An agent can eventually do
   what an engineer can, without a screen; it is given no shortcut around
   validation, permissions or release gates; and the platform works fully
   without any model ([ai-native-architecture.md](ai-native-architecture.md)).
10. **Outcomes belong to the application.** An inspection is not limited to
    pass/fail: parts are classified into outcomes the application defines
    (good, bad, to clean, to rework, unknown, manual review …, with colour,
    order, severity, routing code and acceptance category). Whether an
    inspection ran (completed, invalid, cancelled) is never mixed with what
    it found: "unknown" is a valid answer, a failed run is none. Vision
    tools return findings, geometry, measurements and validity, and leave
    the decision to the workflow ([datasets.md](datasets.md#outcomes)).

## Comprehensive classical vision (permanent requirement)

OpenVision aims at near-comprehensive coverage of the relevant OpenCV and
OpenCV contrib functionality, so that an engineer or an agent never has to
write Rust to reach an existing algorithm. This is a standing product
requirement, achieved progressively from Milestone 6 on:

- **OpenCV is an optional extension**, never a dependency of the engine,
  the session or ordinary mathematical workflows. A workflow that uses an
  OpenCV node stays readable and recoverable where OpenCV is not
  installed, with a structured diagnostic.
- **Coverage is tracked in a machine-readable inventory** per OpenCV
  release: every relevant API family with its module, upstream identity,
  OpenVision node, strategy, platforms, tests and a status (supported,
  generated, custom adapter, partial, planned, platform-specific,
  unavailable, excluded, with the reason). Overloads are not counted as
  separate tools.
- **Wrappers are generated where that is sound** (bindings metadata,
  curated parameter specifications, explicit overrides), deterministic and
  never edited by hand; stateful algorithms, native resources and
  callbacks get written adapters. Types map onto OpenVision's own image,
  matrix, mask, label-map and scalar-field types, never onto binding types.
- **High-level industrial tools are a separate requirement**: calipers,
  edge pairs, robust fitting, find line/circle, pattern matching with
  prepared models, blob analysis, golden-image comparison. They are built
  on low-level operations but are judged as tools engineers use, not as
  wrappers.

The milestone specification is
[specifications/m6-classical-vision.md](specifications/m6-classical-vision.md).

## Long-term scope

Classical image processing, metrology, pattern matching, code reading, OCR
and 3D; control flow, variables, state machines and events; spatial
fixtures and calibration; debugging and profiling; standalone runtime
export; cameras, PLCs, robots and fieldbuses. In particular (added
2026-12-09, planned in
[specifications/later-milestones.md](specifications/later-milestones.md)):

- **Reusable visual function libraries.** Node groups, reusable subgraphs
  and typed functions, workflow templates, versioned components with
  dependencies, private company libraries shared across projects,
  import/export, packaging visual functions as extensions, each tested and
  benchmarked on its own and discoverable by agents.
- **A professional overlay system.** Non-destructive overlays built by
  workflows (geometry, contours, masks, heatmaps, measurement annotations),
  conditional styling, layers, selection and hit testing, extension
  primitives and renderers, development/diagnostic/production categories,
  programmatic retrieval.
- **Dataset management and annotation.** Browsing and playback, import and
  acquisition, metadata and immutable versions, partitions; labels, boxes,
  rotated boxes, polygons, masks, keypoints, measurement ground truth, OCR
  text, anomaly and ignore regions and extension annotation types, built on
  the same geometry, frames, ROIs and overlays as inspection; review,
  assisted and workflow-driven labelling, propagation, active learning,
  quality checks, common formats.
- **Deep learning and AI inference.** Typed tensors, model resources and
  inference backends behind an extension contract, so that the same
  workflow runs on a local CPU or GPU, an industrial PC, a workstation, an
  embedded accelerator, an inference server or — where explicitly
  configured — a remote or cloud backend. Edge deployment is an important
  capability, not a limit on the architecture. Local, offline execution is
  first-class; remote execution is optional and needs explicit network,
  data-sharing and credential permissions. Classification, detection
  (also oriented), semantic and instance segmentation, anomaly models,
  keypoints and pose, OCR, embeddings and custom models are ordinary
  workflow nodes whose results reuse the classical representations
  (images, masks, label maps, scalar fields, contours, geometry in frames,
  poses, findings, measurements, outcomes, overlays, diagnostics), so they
  combine with classical vision, fixtures, metrology and logic.
- **Model management and training.** A versioned model registry with
  checksums, processing specifications, licences and dataset references;
  evaluation, comparison, transfer learning, experiment tracking,
  quantisation, hardware optimisation, approval, controlled retraining and
  drift detection; training in separate workers through open-source
  frameworks and Anomalib, never inside the production runtime.
- **AI agents and an embedded assistant.** An MCP server (`ov-mcp`,
  Milestone 4.5: discovery, inspection, patches, runs, tests, benchmarks,
  image previews and spatial values over stdio, with permission profiles)
  and later an embedded engineering assistant that build, explain, test and
  tune workflows through the same services as people, with permissions,
  approval and audit. Extensions contribute tools for agents as they
  contribute nodes.

Milestones 1–4 exist (see the README); the [roadmap](roadmap.md) is the
authoritative statement of status.

## An engineering environment, not a set of tools

Added 2026-12-13; planned for M9 and M9.25 in
[specifications/m9.25-integrated-engineering-experience.md](specifications/m9.25-integrated-engineering-experience.md).
Algorithms and editors are not enough. An engineer also has to organise whole
projects, see what a change means, find out why an inspection failed, try
something without endangering what works, and learn what is unfamiliar. Eight
capabilities serve that, and they are parts of one product:

1. **Projects**: resources with an identity of their own, what uses what, and
   whether the project is whole. A single workflow file still needs none.
2. **Comparison by meaning**: what changed in the inspection, apart from what
   was only moved on the canvas; Git for those who use it.
3. **Debugging** from a wrong result back to the node, the image and the
   number it came from, on recorded evidence.
4. **Scratchpads**: an experiment leaves the workflow as it is until a person
   takes it over.
5. **Dragging between workspaces**: what is dragged is a resource with its
   type, not a text or a copy of its pixels.
6. **Live previews** by the real algorithms, never mistaken for a result.
7. **One place for work in the background**, which says the truth about what
   can be paused and what has stopped.
8. **Learning** in context and offline.

They share identities, commands, services and ways of interaction. Each
exists without a screen first.

### How it should feel

Modern, neutral, calm and precise: the picture, the graph and the numbers come
first, and what surrounds them is quiet. The depth of a professional platform,
with one thing to do at a time in view. *Alive without being noisy, intelligent
without being unpredictable, powerful without being overwhelming.* Twenty
principles and the rules every new piece of interface follows are in
[ux/README.md](ux/README.md); the redesign is M9.25
([specifications/m9.25-ui-ux-product-experience.md](specifications/m9.25-ui-ux-product-experience.md)).
Whether it is pleasant is judged by people, not by tests.

The principle behind all of it: *make simple tasks effortless, make complex
tasks accessible, and make every interaction feel responsive, intentional and
coherent.*
