# Inference

How workflows run models. Decision and alternatives:
[ADR 0047](adr/0047-inference-backends.md). Tensors are described in
[tensors.md](tensors.md). Backends: the example extension's reference
interpreter (M6.5-B, **not** a neural network) and ONNX Runtime
(`openvision.onnx`, M6.5-C, ADR 0048, builds with `--features onnx`).

## Backends

- **What a backend is.** An extension registers a backend with
  `Registrar::register_inference_backend`. A backend describes:
  - its formats and the file suffixes that go with them;
  - the element types it accepts and its support for dynamic shapes and
    batches;
  - whether it runs remotely, and its limitations;
  - its availability (or the reason it is unavailable);
  - its devices, each with a kind, provider, memory and whether it is
    usable now.
- **Naming.** A backend's id is in its extension's namespace
  (`example.reference`). Discovery calls are contained: a backend that
  panics is reported unavailable.
- **Discovery** runs nothing. Three ways to list the backends:

  ```sh
  ov backends            # text; --json for programs (schema openvision.backends)
  ```

  - `Catalog::backends` for the desktop;
  - MCP `search_catalog` with kind `backends`;
  - `ov nodes --json` (`backends`).
- **Stages of a backend.** Reports distinguish:
  1. registered;
  2. available, meaning loadable;
  3. a device available.

  Whether a model is compatible is known only from `ai.model.inspect`.
  Whether it actually ran, and where, is known only from `ai.infer`'s
  `backend`, `device`, `provider` and `notes` outputs.

## Nodes (`openvision.ai`)

| Node | What it does |
| --- | --- |
| `ai.model.load` | Reads a model file (≤ 2 GiB, not through a symbolic link) with a checksum. The format comes from the suffix or is given. External data is read only by plain name from the model's folder. |
| `ai.model.inspect` | Inputs and outputs as `ai.tensor_spec` structures (name, element type, fixed lengths with −1 where they vary, dimension names), and the backend that read them. Prepares nothing. |
| `ai.tensor_map.single`, `make`, `insert`, `get`, `names` | Build and read named tensors. |
| `ai.infer` | Runs a model on a tensor map (described below). |

`ai.infer` does the following, in order:
1. **Chooses a backend:** the one named, or the first available one that
   reads the model's format, in id order.
2. **Requires the device** (`cpu` by default) to exist and be usable. It
   never falls back to another device.
3. **Reuses a prepared session or prepares one.** At most four per node,
   least recently used first out, cleared by a reset.
4. **Checks the inputs:** names, element types, ranks, fixed dimensions,
   and symbolic dimensions consistent across inputs.
5. **Runs the model.**
6. **Checks the outputs** the same way.
7. **Reports** the backend, device, provider and notes.

A failure is an invalid run. A cancelled run never publishes outputs.

## Model resources (ADR 0049)

A model resource is a `*.ovmodel.json` description beside the model file
and its external data, each with its SHA-256.

- **The description records:**
  - identity: id and version;
  - what the model is: task, labels, model format;
  - the schema a backend read when the model was described;
  - provenance: source, author, licence, created, imported from, training
    data, evaluation, notes;
  - the pre- and postprocessing configuration, kept verbatim for M6.5-E.
- **Importing** is a workflow:
  [`examples/inference/import_model.ovflow.json`](../examples/inference/import_model.ovflow.json)
  runs `ai.model.load`, then `ai.model.describe`. Its `model` output is
  saved with `ov resource export … --output model --to models/x.ovmodel.json`,
  MCP `export_resource` or the desktop's "Save as file". The artefact is
  written as `<stem>.<suffix>`; external-data files keep the names the
  model uses.
- **Opening.** `ai.model.open` verifies every file, holds them in memory
  and serves only the recorded files to the backend. A changed byte is
  `checksum-mismatch`. A Version or SHA-256 set on the node pins the
  reference: another file is `model-version-mismatch`
  ([`use_model.ovflow.json`](../examples/inference/use_model.ovflow.json)).
- **Upgrading** is an explicit edit of those constants, or a second function
  beside the first. The old files stay.
- **Typed functions.** The agent tool `openvision.ai.model_function` (MCP,
  or `ov tool`) turns a model's description into the `EditCommand`s of a
  subgraph:
  - one `core.tensor` input per model input and one output per model
    output, each described with its element type and dimensions;
  - the open node pinned to the model's version and checksum.

  An agent applies them with `edit_workflow` and calls the subgraph like
  any function (`an_agent_imports_a_model_and_uses_it_through_a_typed_function`).
- **Status** is derived, never stored:
  - missing: `model-not-found`;
  - corrupted: `checksum-mismatch`;
  - incompatible: inspection fails, or `model-schema-changed` (another name, type, rank or fixed length);
  - compatible: it runs;
  - verified: a test suite passes.

## Preprocessing and postprocessing (ADR 0050)

- **No AI-specific coordinates.** Every step keeps the image's placement
  (`ImageSpatial`, ADR 0032), and decoders map through it.
  - Pixel `(i, j)` covers the unit square from `(i, j)`.
  - Box and point coordinates are continuous pixel coordinates of the
    image the model saw.
- **Preprocessing** (`ov-std`):
  - `std.image.letterbox`: fit, keep the aspect ratio, pad with a given
    fill; an odd leftover pixel goes right and down; outputs Scale, Left
    and Top;
  - `std.image.pad` and `std.image.center_crop`;
  - the existing `crop` (regions of interest), `resize`, `rotate` and
    `map_frame` (fixtures);
  - then the tensor nodes: layout, channel order with `gather`, `cast`,
    `scale_offset`, `normalize`. Every setting is an input; nothing is
    assumed from an architecture.
- **Postprocessing** (`openvision.ai`):
  - `ai.boxes.convert`: `xyxy`, `xywh` or `cxcywh` with scale and offset,
    for normalised or otherwise scaled boxes;
  - `ai.nms`: greedy, class-aware with `classes`, deterministic ties, NaN
    never kept;
  - `ai.boxes.to_frame`: polygons and centres;
  - `ai.points.to_frame`;
  - `ai.grid.to_image`: an output map as a `gray32f` image placed over the
    model's input image, so overlays and linked views align it with the
    source.
- **Verified** (`crates/ov-ai/tests/spatial.rs`). A rectangle drawn at
  known source coordinates is found again by thresholding the
  preprocessed pixels and mapped back. The cases:
  - letterbox with asymmetric padding;
  - odd sizes with a centre crop and then a letterbox;
  - a region of interest with a non-uniform resize;
  - a 30° rotation (centre);
  - a stride-8 output grid.

  The tolerances are the preprocessing's pixel size. The centre crop maps
  back exactly.
- **Example.** [`examples/preprocessing`](../examples/preprocessing)
  letterboxes an image, suppresses overlapping candidate boxes (fixed
  values standing in for a detector) and maps the kept one back onto the
  drawn rectangle, centre (25, 18), worked out by hand.

## Classification and detection (ADR 0051)

- **`ai.classify`** decodes a score vector `[C]` (or `[1, C]`).
  - The activation is applied only when asked: `none`, `softmax` or
    `sigmoid`. `score_kind` records how the scores were made, and a
    softmax value is not called calibrated.
  - Modes: `multiclass` accepts the best class if it reaches its
    threshold; `multilabel` accepts every class that does. Thresholds are
    global or per class; top-K limits the list.
  - `unknown` is a valid answer when nothing is accepted, distinct from a
    failed inference.
  - Results are `ai.class_score`: class id, label, score, rank, accepted,
    score kind.
- **`ai.detect`** turns boxes and scores into `ai.detection`s.
  - Inputs: boxes `[N, 4]` in a format, and scores `[N]` with optional
    classes, or class scores `[N, C]`.
  - Steps: score threshold, kept classes, NMS (per class or across), a
    maximum count.
  - Each detection has a per-run index, class, label and score, and its
    geometry in the source frame as standard types: a `std.polygon`, a
    `std.point2d` centre and `std.rectangle` bounds. Crops, regions,
    measurements and per-component loops take them unchanged.
  - Model layouts (YOLO-style `[1, 4 + C, N]`, SSD-style) are rearranged
    first with tensor nodes; no family is built in.
- **Examples** with ONNX Runtime, in
  [`examples/onnx-inference`](../examples/onnx-inference). Both models
  are **constructed analytically, not trained**:
  - `classify_brightness`: logits `(6 − 12m, 0, 12m − 6)` from the image
    mean; dark at 0.96705 for `parts.pgm`, unknown at threshold 0.99;
  - `detect_parts`: a sliding-window detector whose scores are 16 × 16
    window means. It finds both squares of `parts.pgm` after a letterbox,
    and maps their centres back to (64, 48) and (16, 80).

  The expected values are worked out by hand. No claim about model
  quality follows from them.

## Segmentation (ADR 0052)

- **No AI mask format.** Results are the representations the classical
  tools use, placed over the image the model saw:
  - `gray32s` label images: class indices, `−1` unassigned, never colours;
  - `gray8` 0/255 masks;
  - `gray32f` confidence.
- **`ai.segment.semantic`**: class grids `[C, H, W]` or one channel
  `[H, W]`; activation; best class per cell (lower index on ties); an
  optional minimum score; the mask of one class or of everything but the
  background; cells per class.
  - Resize label images with nearest interpolation only (the standard
    library refuses bilinear on `gray32s`).
- **Instances.**
  - `ai.segment.prototypes`: prototype × coefficient masks.
  - `ai.segment.instances`: `ai.instance`s, each with its own mask; they
    may overlap. `drop_empty` leaves out those whose mask has no cell;
    `empty` counts them either way.
  - `ai.instances.flatten`: one label image with an explicit overlap
    policy: `score`, `order` or `reject`.
- **Classical tools on AI masks.** `std.segment.label` and
  `std.segment.blobs` measure an AI mask in the frame unchanged
  (`the_classical_blob_tools_measure_an_ai_mask_in_the_frame`).
- **Example.** `examples/onnx-inference/segment_parts` uses a constructed
  segmenter (2 × 2 means through a 1 × 1 convolution, **not trained**) and
  runs segmentation → class mask → components → centroids → outcome. Two
  parts of 256 cells, at (64, 48) and (16, 80), worked out by hand; a
  wrong expected count gives a valid `ok = false`.

### Prompts

`ai.prompts.to_tensors` turns points on an object, points beside it and a box
around it, all in the frame, into the tensors a promptable segmentation model
takes: positions in the pixels of the image the model sees and a label for
each. The numbers of the labels are inputs; the defaults are those of the
Segment Anything exports. An assistant for annotation is a workflow with such
inputs and a mask as output
([dataset-studio.md](dataset-studio.md#proposals)).
`fixtures/pretrained/workflows/segment_mobilesam.ovflow.json` is one with
MobileSAM, a trained model (45 MB, Apache-2.0 and MIT, fetched with
`node fixtures/pretrained/fetch.mjs mobilesam`);
`examples/onnx-inference/segment_at_points.ovflow.json` one with a small model
constructed for tests.

Three numbers of such a model are often confused. Its **scores** say object
above 0 and are no probabilities. Its **estimated quality** (`iou_predictions`)
is what it expects the overlap with the truth to be; it can be above 1 and is
not measured. Neither is calibrated.

**An image is encoded once.** `ai.infer` keeps answers when *Keep Results* is
above 0 and gives one again when the model (by checksum), backend, device,
options and every input tensor, bit for bit, are the same. Since the input is
the prepared picture, another picture, size or preprocessing is another
question by itself. *Reused* says whether it happened. At most 64 answers and
512 MiB per node are kept, the least recently used goes first, and
`Executor::reset` forgets them.

## Anomaly detection (ADR 0053)

- **References are resources.** Statistics or memory banks are tensor
  resources, computed from good samples with `std.tensor.stack` and
  `std.tensor.reduce` and loaded with `core.tensor.load`.
- **`ai.anomaly.standard_score`**: `|features − mean| / (std + ε)`, the
  diagonal Gaussian deviation.
- **`ai.anomaly.decode`** decodes a map:
  - normalisation (`none`, or `min_max` with given low and high);
  - an optional inspection mask;
  - the normalised map (`gray32f`) and the pixel mask (`gray8`), placed
    over the reference;
  - raw and normalised image scores (maximum or mean);
  - `anomalous`, the threshold decision;
  - the peak in the frame;
  - the number of anomalous cells.

  Regions come from `std.segment.label` and `std.segment.blobs`.
- **Kept apart.** The raw score, the normalised score, the threshold
  decision and the application outcome are separate values. Scores are
  not probabilities, models' scores are not compared, and an anomaly is
  not called a defect.
- **Example.**
  - `train_anomaly` computes per-cell means and deviations from three
    good images, saved as `anomaly_mean` and `anomaly_std` tensors.
  - `inspect_anomalies` scores an image against them: the spot of
    `defect.pgm` is one region of 4 cells, peaking at (100, 20), with
    79.596 reference deviations; the good images stay below 4.
  - Both use a **constructed** feature extractor (8 × 8 cell means, not a
    trained network) run by ONNX Runtime. The values are worked out by
    hand. Nothing is claimed about anomaly-detection quality, and no
    PatchCore, PaDiM or EfficientAD model is run.

## Device selection and fallback (ADR 0055)

- **Policies.** `ai.infer` takes a `policy`:
  - `exact` (the default and the earlier behaviour): the named device, or
    `device-unavailable`;
  - `cpu_only`: the first available CPU device;
  - `provider`: the first available device of the named execution
    provider;
  - `prefer`: the named device if usable, else the CPU;
  - `automatic`: the first available GPU, then NPU, then other local
    device, else the CPU. It never chooses a remote device.
- **Fallback.** Only `prefer` and `automatic` fall back, also when
  preparing a session on the chosen device fails. `requested` states the
  policy, `device` where the model actually ran, and `fallback` why they
  differ (empty when they do not).
- **Accelerators.** None is verified in this repository.
  - The ONNX Runtime package used is CPU-only. GPU and NPU devices that
    ONNX Runtime reports are listed as unavailable.
  - The example extension declares an always-unavailable accelerator and
    a GPU that always fails to prepare, to test these paths.
  - A GPU claim needs a GPU-enabled runtime, the hardware and a run with
    reference outputs.

## Precision (ADR 0055)

Quantisation lives inside a model (QDQ or QLinear operators, with their
scales and zero points as initialisers); OpenVision never quantises
implicitly. `compare_precision` runs the constructed brightness
classifier in f32 and with 8-bit activations (scale 0.05, zero point 0)
on the same images, with values worked out by hand and checked by ONNX
Runtime 1.32.0 on the CPU (Windows 11 local, 2026-12-11; CI job `ONNX
Runtime`):

| Image | f32 mean | f32 score (dark) | 8-bit mean | 8-bit score (dark) | Difference | Label |
| --- | --- | --- | --- | --- | --- | --- |
| `parts.pgm` | 0.215686 | 0.967052 | 0.233333 | 0.959303 | 0.007749 | dark, both |
| `defect.pgm` | 0.226307 | 0.962584 | 0.243750 | 0.953904 | 0.008680 | dark, both |

What this shows and what it does not:

- **Shown.** The difference comes from the 8-bit rounding of the pixels
  (20/255 → 0.10, 230/255 → 0.90), not from the runtime.
- **Not measured.** Latency and memory are not measured here (M6.5-M).
- **Not known.** A trained model's sensitivity to quantisation is not
  known from this.
- **Earlier evidence.** f16 tensors are run by `half_double` in the
  runtime tests.

## Remote backends (ADR 0055)

- **The contract.** `ov_core::inference::remote` defines it:
  - binary messages (a JSON header and `.npy` tensors);
  - a `RemoteTransport` that the host supplies;
  - `RemoteBackend`, which needs an explicit `RemoteConfig`: an endpoint,
    a credential *name*, a timeout, size limits and a data-sharing
    acknowledgement;
  - `RemoteServer`, a reference server answering from any local backend.
- **Models.** They are referenced by checksum and never uploaded.
- **Failures.** They have stable `remote-*` codes, and nothing selects
  another backend after one.
- **Verification.** The example extension serves its reference backend
  over a loopback transport, run through `ai.infer`.
- **Not covered.** No network transport and no production service exist,
  and nothing registers a remote backend by itself.

## Keypoints, embeddings and text (ADR 0054)

- **`ai.keypoints.decode`** reads heatmaps `[K, H, W]` or points
  `[K, 2]` / `[K, 3]` and returns named `ai.keypoint`s in the reference's
  frame, each with a score and `visible`.
  - From heatmaps, a keypoint is the best cell's centre; there is no
    sub-cell refinement.
  - A pose comes from two keypoints with `std.transform.from_points`.
- **`ai.embedding`** carries the producing model's id and version. The
  nodes:
  - `ai.embedding.from_tensor` makes one, optionally normalised;
  - `ai.embedding.compare` uses cosine, Euclidean or dot;
  - `ai.embedding.nearest` ranks labelled references.

  Embeddings of different models are refused even when their lengths
  match.
- **`ai.ocr.ctc_decode`** does greedy CTC decoding with an explicit
  alphabet and blank index. Its score is the mean value of the emitted
  characters, not a probability. Recognised text is untrusted data.
- **Examples.** Both models are **constructed** (cell means, not trained),
  run by ONNX Runtime, with values worked out by hand:
  - `locate_marks`: heatmap keypoints and the pose they define (angle
    −36.87°, spacing 80 for marks 3-4-5 apart). A missing mark is reported
    as not visible.
  - `match_parts`: the nearest labelled reference by Euclidean distance
    (2·√192/255 for a neighbouring good image); another model's embedding
    is refused.
- **OCR** is verified only on hand-made score sequences
  (`crates/ov-ai/tests/vision.rs`). No recognition model is run.

## Cancellation

Each session says what it can do:
- `between_runs`: an inference in progress runs to its end;
- `during_run`: the backend checks the token while it runs. The reference
  backend checks between its steps.

`ai.infer` checks before it starts and again after the backend returns.
A result that finishes after cancellation is discarded.

## Models are untrusted

- **Reading.** `ai.model.load` bounds the file size and refuses symbolic
  links.
- **External data.**
  - A backend reads external data only through
    `ModelArtifact::companion`. It accepts plain file names in the model's
    folder: no directories, `..`, absolute or drive paths, and no links.
  - Tested with `../outside.npy`, `/etc/passwd` and `C:\x.npy`
    (`models_are_read_safely`).
- **Not a sandbox.** In-process native inference cannot be sandboxed. The
  limits above stop file escapes, not a malicious native runtime. Isolated
  workers remain possible behind the same contract.

## ONNX Runtime

- **Models and data.** Models are read as untrusted:
  - the IR version, opsets and external-data locations are read from the
    protobuf by OpenVision first;
  - external data is read through the confined companion reader and
    handed to ONNX Runtime in memory, so it never opens a file;
  - no custom-operator library is ever loaded (`unsupported-operator`).
- **Inputs and outputs.** Inputs are passed as views of the tensors'
  buffers. Outputs are copied into new tensors.
- **Cancellation** is `during_run`: a watcher calls `RunOptions::terminate`,
  so a long run stops between kernels (tested: a run of 400 matrix
  products stopped about 150 ms after cancellation).
- **Device.** CPU execution provider only; other devices ONNX Runtime
  reports are listed unavailable (M6.5-J).
- **Example.** [`examples/onnx-inference`](../examples/onnx-inference)
  runs Mul/Add/ReduceSum graphs, with the bias inline or in an
  external-data file, and expects the same hand-computed totals as the
  reference backend.

## Example

[`examples/inference`](../examples/inference) runs
`affine.exmodel.json`, a program of the reference backend:
- `y = x · scale + bias`, with the bias read from `bias.npy` beside the
  model;
- `total = Σ y` over the last axis.

It has two named inputs (`scale` is not an image) and two outputs, with a
symbolic `batch` dimension. Its test suite expects totals [322.5, 655.5],
worked out by hand. It also expects `device-unavailable` for the declared
but unusable `example-accelerator:0`, and `model-not-found`.

## Hybrid demonstrations

[`examples/hybrid-ai`](../examples/hybrid-ai) combines models with the
classical tools: a detector only says where to look and Find Rectangle,
a fixture and Find Circle measure each part; a segmenter's mask is
measured by the M6 blob tools and OpenCV contours in one workflow. The
models are constructed, not trained; the README lists the cases and how
the expected values were worked out.

## Seeing results (ADR 0056)

- **Overlays.** `ai.detection` (box polygon, rotated or not, with
  "label score"), `ai.instance` (mask raster in the class colour, box,
  label) and `ai.keypoint` (point, label, circle when visible) are drawn
  through the ordinary overlay contract, in the desktop and for agents
  (`get_output`, `literal_overlays`).
- **Tensor windows.** A tensor is never sent whole. A window fixes the
  leading axes by index (batch, channel), gives the statistics of what
  remains (count, min, max, mean, standard deviation, NaN, infinities)
  and at most 4096 elements from an offset. A device tensor reports the
  bytes copied to read it.
  - Desktop: "Elements" on a tensor output in the inspector.
  - MCP: `inspect_tensor` (document, node, port, index, offset, limit).
  - CLI: `ov tensor FILE [--index 0,1] [--offset N] [--limit N] [--json]`
    on `.npy` or `*.ovtensor.json` files.

## Not yet

- **Trained networks in the examples.** The ONNX examples are small
  graphs written by a deterministic generator (`ov_onnx::fixtures`),
  labelled as constructed, not trained.
- **Desktop model management.** Importing and checking models goes
  through `ov resource` and MCP; the desktop has no model manager yet.
- **Result inspectors.** Classification, detection and anomaly results
  are shown by the generic value view and overlays; dedicated inspectors
  (top-K, candidates, thresholds) are not implemented. Tensor histograms
  and feature-map images are not either.
