# OpenVision

An open-source, cross-platform industrial machine vision platform: a visual
programming IDE, a headless execution engine and an extension SDK. The goal is
a tool comparable in purpose to commercial vision suites, in which users are
never limited to the functionality the original developers shipped.

**Status: milestones 1 to 8 are done, milestone 8.5 (training and active
learning) is in progress.** There is a headless engine
with a CLI and an MCP server, and a desktop editor on top of them. There is no
camera interface and no production runtime yet, and no statement
about physical accuracy on a real set-up. [docs/roadmap.md](docs/roadmap.md)
says exactly what is and is not implemented,
[docs/desktop.md](docs/desktop.md#limitations) the limits of the editor.

## What works today

- Strongly typed, versioned workflow files (`*.ovflow.json`) with declared
  inputs and published outputs.
- An extension SDK (`ov-core`) through which *all* types and nodes are
  registered — including the built-in ones.
- Validation with structured diagnostics, cycle detection and a
  dependency-ordered execution plan.
- An executor with per-node timing, failure propagation, cancellation and
  output validity states.
- Composition and control flow in the workflow format: subgraphs called
  like functions, `if` and `match` that run only the chosen branch,
  `for_each` and `repeat` with a bound in the file, state variables with a
  required order, `try` with a fallback, run budgets.
- Changes as data: atomic transactions, patches with references and dry
  runs, extracting nodes into a subgraph; a content hash guards files.
- Traces of nested runs at three levels, bounded, with inclusive and own
  time.
- Spatial foundations: quantities with explicit units, planar geometry
  with invariants, named coordinate frames and transforms, fixtures found
  in the image (and checked against the acquisition they belong to),
  regions of interest with explicit clipping, overlays and handle editing,
  and measurements that need a calibration to become millimetres.
- A standard library (arithmetic, logic, collections, image load /
  grayscale / threshold / crop, geometry, frames, fixtures, regions,
  measurements) and an independent example extension that adds its own
  types, functions and an annulus region with overlay and handles.
- Classical vision (own and, optionally, OpenCV), camera calibration with
  uncertainties, and inference through an optional ONNX Runtime.
- Datasets with immutable versions, an annotation editor, partitions, quality
  checks and evaluation with confidence intervals
  ([docs/dataset-studio.md](docs/dataset-studio.md),
  [docs/evaluation.md](docs/evaluation.md)).
- Training on these datasets, optional and in a process of its own:
  classifiers, detectors, segmenters, keypoints, text, embeddings and four
  anomaly methods, exported as ONNX models that are proven, evaluated and
  released by a person; and a choice of the samples worth annotating next
  ([docs/training.md](docs/training.md)).
- A CLI: `ov nodes | types | functions | inspect | validate | patch | run | test | bench | migrate | calibration | data | eval | train | …`,
  with JSON output for programs ([docs/machine-interface.md](docs/machine-interface.md)).
- A headless editing session (`ov-session`): edit commands, undo/redo,
  validation, layout sidecar, runs with intermediate results.
- OpenVision Studio, a desktop editor (Tauri 2, Svelte 5): node library,
  graph editor, inspector, problems, results, timings and an image viewer.
  Nodes are drawn from backend definitions — an extension's node needs no
  frontend code.

## Try it

Requires stable Rust (1.85 or newer).

```sh
cargo run -p ov-cli -- run examples/foreground-ratio/foreground_ratio.ovflow.json -i image_path=sample.ppm
cargo run -p ov-cli -- test examples/foreground-ratio/foreground_ratio.ovtest.json
cargo run -p ov-cli -- test examples/dimensional-inspection/dimensional_inspection.ovtest.json
cargo run -p ov-cli -- test examples/width-tolerances/width_tolerances.ovtest.json
cargo run -p ov-cli -- test examples/component-inspection/component_inspection.ovtest.json
cargo run -p ov-cli -- test examples/fixtured-inspection/fixtured_inspection.ovtest.json
cargo run -p ov-cli -- run examples/component-inspection/component_inspection.ovflow.json --events
cargo run --release -p ov-cli -- bench examples/foreground-ratio/foreground_ratio.ovflow.json -i image_path=sample.ppm
cargo run -p ov-cli -- nodes
```

The desktop editor additionally needs Node.js ≥ 22, pnpm and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/):

```sh
cd apps/desktop
pnpm install --frozen-lockfile
pnpm tauri dev
```

Then open `examples/foreground-ratio/foreground_ratio.ovflow.json` and press
Run. A workflow saved from the editor runs unchanged with `ov run`.

`examples/dimensional-inspection` judges a list of measurements against a
tolerance. It needs no image and shows the programming model: a structure
constant, an enum that selects the strategy, configuration variables,
expressions, generic collection nodes, and types and functions contributed
by the example extension ([examples/dimensional-inspection/README.md](examples/dimensional-inspection/README.md)).

`examples/component-inspection` inspects every detected component of a
part with one reusable subgraph: a loop that calls it, a `match` on the
inspection mode, a `try` around the statistics, and a suite that tells
accepted, rejected and invalid inspections apart. Its detections are
supplied as data.

`examples/fixtured-inspection` finds a part in an image, places regions of
interest defined in the part's frame (one of them a shape from the example
extension) through the fixture, and measures their foreground in mm² with a
calibration and tolerances. Its suite covers moved and rotated parts,
rejected parts, and invalid inspections (no part, a region off the image)
([examples/fixtured-inspection/README.md](examples/fixtured-inspection/README.md)).

## Documentation

| Topic | Document |
| --- | --- |
| Goals and principles | [docs/product-vision.md](docs/product-vision.md) |
| Crates and dependency rules | [docs/architecture.md](docs/architecture.md) |
| Operating OpenVision by AI agents: principles, current state, plan | [docs/ai-native-architecture.md](docs/ai-native-architecture.md) |
| Milestones and status | [docs/roadmap.md](docs/roadmap.md) |
| Subgraphs, nested execution, budgets | [docs/subgraphs.md](docs/subgraphs.md) |
| Branches and bounded loops: `if`, `match`, `for_each`, `repeat` | [docs/control-flow.md](docs/control-flow.md) |
| State variables, effects and resources, `try` | [docs/state-and-effects.md](docs/state-and-effects.md) |
| Transactions, patches with references and dry runs, extracting a subgraph | [docs/transactions.md](docs/transactions.md) |
| The command line for programs: JSON schemas, exit codes, `inspect`, `patch`, the compact projection | [docs/machine-interface.md](docs/machine-interface.md) |
| Traces of nested runs, levels and bounds, progress, debugging in the editor | [docs/tracing.md](docs/tracing.md) |
| Measured performance | [docs/benchmark-results.md](docs/benchmark-results.md) |
| Building, testing, conventions | [docs/development.md](docs/development.md) |
| Writing extensions | [docs/extension-sdk.md](docs/extension-sdk.md) |
| Graph and execution semantics | [docs/execution-model.md](docs/execution-model.md) |
| Types, values, images | [docs/type-system.md](docs/type-system.md) |
| Standard node library | [docs/standard-library.md](docs/standard-library.md) |
| Variables | [docs/variables.md](docs/variables.md) |
| Expressions | [docs/expressions.md](docs/expressions.md) |
| File formats | [docs/project-format.md](docs/project-format.md) |
| Editing API for frontends | [docs/editing-session.md](docs/editing-session.md) |
| Desktop application | [docs/desktop.md](docs/desktop.md) |
| Workflow tests, testing OpenVision | [docs/testing.md](docs/testing.md) |
| Benchmarks | [docs/benchmarking.md](docs/benchmarking.md) |
| Decisions | [docs/adr/](docs/adr/) |

## License

Apache-2.0 (see [LICENSE](LICENSE) and
[ADR 0007](docs/adr/0007-apache-2-license.md)).
