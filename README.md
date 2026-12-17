<div align="center">

# OpenVision

**An open, extensible platform for industrial machine vision.**
Build inspections as graphs, prove them on datasets, train and release models,
and run the very same workflow headless, from the command line or from an AI agent.

[Try it](#try-it) · [What it does](#what-it-does) · [Documentation](#documentation) · [Roadmap](docs/roadmap.md) · [License](#license)

<img src="docs/images/readme/inspection.png" alt="OpenVision Studio: an industrial inspection workflow, its measurements drawn over the part, and the samples of a caliper in the results" width="100%">

</div>

OpenVision is a visual programming studio, a headless execution engine and an
extension SDK, written in Rust with a Tauri 2 and Svelte 5 desktop editor. It is
meant to be comparable in purpose to commercial vision suites, with one
difference: nothing is reserved to the people who wrote it. Every type and every
node, the built-in ones included, is registered through the same SDK an
extension uses.

> [!NOTE]
> **Status.** Milestones 1 to 9 are done; milestone 9.25, a redesign of the
> desktop experience, is in progress. There is no camera interface and no
> production runtime yet, and no claim about physical accuracy on a real
> set-up. [docs/roadmap.md](docs/roadmap.md) says exactly what is and is not
> implemented, [docs/desktop.md](docs/desktop.md#limitations) the limits of the
> editor.

## What it does

<table>
<tr>
<td width="50%" valign="top">

### Workflows as graphs
Typed, versioned workflow files (`*.ovflow.json`) with declared inputs and
published outputs. Subgraphs called like functions, `if` and `match` that run
only the chosen branch, bounded `for_each` and `repeat`, state variables with
a required order, `try` with a fallback, run budgets.

</td>
<td width="50%" valign="top">

### See every step
Run on change, look at what any node made, compare images, pause a debug run
at a node or a failure, step, watch values, profile time and memory, and reuse
results that did not change.

</td>
</tr>
<tr>
<td valign="top">

<img src="docs/images/readme/workflow-dark.png" alt="A workflow in the dark theme: its graph, the image a node made, its properties and the timings of a run">

</td>
<td valign="top">

<img src="docs/images/readme/debug.png" alt="A debug run paused after a node that failed, with the values computed so far">

</td>
</tr>
<tr>
<td valign="top">

### Classical vision and metrology
Thresholds, blobs, edges, calipers, fitting, pattern search, fixtures and
coordinate frames, regions of interest with handles, measurements with units,
camera calibration with uncertainties. OpenCV is available as an option, never
a requirement.

</td>
<td valign="top">

### Datasets, studies and models
Datasets with frozen versions, an annotation editor, partitions, quality
checks and evaluation with confidence intervals. Training (optional, in a
process of its own), ONNX export proven by OpenVision's own runtime, and
release by a person, never by a metric.

</td>
</tr>
<tr>
<td valign="top">

<img src="docs/images/readme/calibration.png" alt="The calibration studio: a planar calibration with its reprojection errors and diagnostic plots">

</td>
<td valign="top">

<img src="docs/images/readme/annotation.png" alt="Annotating a sample of a dataset: boxes, polygons and a brush, each annotation reviewed by a person">

</td>
</tr>
</table>

### And around it

- **One backend for people, programs and agents.** A CLI with JSON output for
  programs, `ov nodes | inspect | validate | patch | run | test | bench | data | eval | train | …`
  ([machine interface](docs/machine-interface.md)), and an MCP server
  ([`ov-mcp`](docs/mcp.md)) with permissions for anything costly or lasting.
  Changes are data: transactions, patches with dry runs, undo and redo.
- **Extensions first.** `ov-core` is the whole SDK. An extension's node is
  drawn by the editor with no frontend code
  ([extension SDK](docs/extension-sdk.md)).
- **Optional native power.** OpenCV and ONNX Runtime (CPU, and WebGPU as an
  option) are loaded only in builds that ask for them; the default build links
  no native library.
- **Searches and experiments.** Parameter searches (grid, random, Bayesian,
  evolution) that never see locked test data, recordings looked at without
  running anything, and a task center for long work.
- **Version control by meaning.** Git status, comparison of workflows by what
  changed in them rather than by lines, and commits from the editor, never
  made automatically.

## Try it

Requires stable Rust (1.85 or newer).

```sh
cargo run -p ov-cli -- run examples/foreground-ratio/foreground_ratio.ovflow.json -i image_path=sample.ppm
cargo run -p ov-cli -- test examples/foreground-ratio/foreground_ratio.ovtest.json
cargo run -p ov-cli -- nodes
```

The desktop editor additionally needs Node.js 22 or newer, pnpm and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/):

```sh
cd apps/desktop
pnpm install --frozen-lockfile
pnpm tauri dev
```

Open `examples/foreground-ratio/foreground_ratio.ovflow.json` and press Run.
A workflow saved from the editor runs unchanged with `ov run`.

For agents, build the MCP server and point a client at a project:

```sh
cargo build --release -p ov-mcp
claude mcp add openvision -- /absolute/path/to/ov-mcp --root /absolute/path/to/project
```

### Examples worth opening

| Example | Shows |
| --- | --- |
| [dimensional-inspection](examples/dimensional-inspection/README.md) | the programming model without an image: structures, enums, variables, expressions, an extension's types |
| [component-inspection](examples/component-inspection/) | one reusable subgraph per detected component: a loop, a `match`, a `try`, accepted, rejected and invalid parts told apart |
| [fixtured-inspection](examples/fixtured-inspection/README.md) | a part found in the image, regions placed through its fixture, areas in mm² with tolerances |
| [industrial-inspection](examples/industrial-inspection/) | classical inspection tools on industrial images |
| [calibration](examples/calibration/) | planar and camera calibration, measurement through it, and refusal where it does not hold |
| [hybrid-ai](examples/hybrid-ai/) | a model and classical measurement in one workflow |
| [model-training](examples/model-training/README.md) | models trained on licensed pictures, compared with classical and hybrid inspections |

## Documentation

| Topic | Document |
| --- | --- |
| Goals and principles | [product-vision.md](docs/product-vision.md) |
| Crates and dependency rules | [architecture.md](docs/architecture.md) |
| Milestones and status | [roadmap.md](docs/roadmap.md) |
| The desktop application | [desktop.md](docs/desktop.md), [design system](docs/ux/design-system.md) |
| Graph and execution semantics | [execution-model.md](docs/execution-model.md) |
| Subgraphs, branches, loops, state and effects | [subgraphs.md](docs/subgraphs.md), [control-flow.md](docs/control-flow.md), [state-and-effects.md](docs/state-and-effects.md) |
| Types, values, images, expressions, variables | [type-system.md](docs/type-system.md), [expressions.md](docs/expressions.md), [variables.md](docs/variables.md) |
| Standard node library | [standard-library.md](docs/standard-library.md) |
| Writing extensions | [extension-sdk.md](docs/extension-sdk.md) |
| File formats | [project-format.md](docs/project-format.md) |
| Changes as data | [transactions.md](docs/transactions.md), [editing-session.md](docs/editing-session.md) |
| Programs and AI agents | [machine-interface.md](docs/machine-interface.md), [mcp.md](docs/mcp.md), [ai-native-architecture.md](docs/ai-native-architecture.md) |
| Datasets, evaluation, training | [dataset-studio.md](docs/dataset-studio.md), [evaluation.md](docs/evaluation.md), [training.md](docs/training.md) |
| OpenCV and ONNX Runtime | [opencv.md](docs/opencv.md), [onnxruntime.md](docs/onnxruntime.md) |
| Performance | [performance.md](docs/performance.md), [benchmark-results.md](docs/benchmark-results.md), [interaction-performance.md](docs/interaction-performance.md) |
| Tracing and debugging | [tracing.md](docs/tracing.md) |
| Testing | [testing.md](docs/testing.md), [benchmarking.md](docs/benchmarking.md) |
| Building and conventions | [development.md](docs/development.md) |
| Decisions | [adr/](docs/adr/) |

## License

Apache-2.0 (see [LICENSE](LICENSE) and
[ADR 0007](docs/adr/0007-apache-2-license.md)). The typefaces Geist and Geist
Mono that come with the editor are under the SIL Open Font License 1.1.

<sub>The pictures above are taken by the end-to-end scenarios from the built application on Windows in CI, with the workflows and images of `examples/`.</sub>
