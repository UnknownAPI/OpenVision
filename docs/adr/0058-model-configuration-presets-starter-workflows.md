# ADR 0058 — Checked model configuration, presets and starter workflows

Status: accepted (2026-12-11, M6.5 desktop integration). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
"Model management" and "Desktop". Builds on ADR 0049 (model resources) and
ADR 0057 (resources created from source files, the Model Manager).

## Context

A model resource recorded its preprocessing and postprocessing as free
JSON objects: nothing read them, so a person importing a model still had to
build the preprocessing chain by hand (resize, channel order, normalisation,
layout, padding), and nothing stopped a record that did not match the
model. The pretrained verification (`fixtures/pretrained`) showed how
easily this goes wrong: SqueezeNet 1.0 needs Caffe conventions (BGR, mean
[104, 117, 123], no scaling) and returns "mosquito net" for every photo with
the usual RGB ImageNet normalisation; PP-OCRv5 needs a height-48 resize
with PaddleOCR's own rounding, right padding to 320 and BGR order.

The acceptance brief asked for metadata-driven configuration, presets that
do not hide configuration, a test interface that reuses workflow execution
("no separate inference engine"), and the same operation for the desktop,
the CLI and MCP.

## Alternatives

- **Universal defaults** (ImageNet RGB mean/std for every image model).
  Rejected: the verification shows they are wrong for real models, and the
  brief forbids defaults that override a model's requirements.
- **A model-test runner** in the session that preprocesses, infers and
  decodes directly. Rejected: a second inference path beside workflows,
  with its own results, traces and overlays.
- **Presets as code** (a preset node per model family). Rejected: hides
  the configuration and cannot be edited.

## Decision

1. **Configuration is a checked format.** `ov_ai::preprocess::Preprocessing`
   (input, element type, layout, channel order, crop, resize mode with
   interpolation and PaddleOCR rounding, letterbox fill, scale, mean, std,
   padding, quantization) and `ov_ai::presets::Postprocessing` (decoder
   node, model output per decoder port, reshape, parameters, published
   ports) are parsed when a model resource is created or described; unknown
   fields are refused (`invalid-preprocessing`, `invalid-postprocessing`)
   and the input and output names must exist in the model's schema. Their
   JSON Schemas are part of the source's options, so frontends generate
   their forms from metadata. An empty object means "not recorded"; there
   is no default preprocessing.
2. **`ai.preprocess`** applies a resource's recorded preprocessing to an
   image and returns the input map, the tensor, the image the tensor was
   made from and the input name; the resized image keeps the spatial
   mapping to the source. Resampling moved to `ov_core::imaging` so that
   `ov-std` and `ov-ai` share one implementation (area, bilinear, nearest).
3. **Presets are option sets** (`SourcePreset`, SDK 0.11) listed with a
   resource source. Choosing one fills the visible form; every value stays
   editable and is saved in full in the resource. `openvision.model` ships
   `imagenet_caffe`, `imagenet_torchvision`, `ssd_tensorflow`,
   `fcn_torchvision` and `ppocr_recognition`, each the conventions the
   pretrained verification established.
4. **A starter workflow** (`ResourceSource::starter`, SDK 0.11) is an
   ordinary workflow that tries a resource on its own. For a model it is
   `ai.model.open` pinned to the resource's version and checksum,
   `ai.preprocess`, `ai.infer`, one `ai.tensor_map.get` per decoder port,
   reshapes and the decoder; it publishes the raw tensors, the decoded
   results, the preprocessed image and the input tensor. The host
   (`ov_engine::starter_workflow`) calls the source contained, completes
   untyped outputs from the compiler's resolved types and
   `ov_engine::create_starter` writes it only if it compiles, never over an
   existing file unless asked (`workflow-exists`). Testing a model is
   running that workflow: traces, overlays, tensor inspection, datasets and
   comparison are the workflow tools that exist.
5. Same operation everywhere: `Session::create_starter`, `ov resource
   starter`, MCP `create_starter_workflow`, the Model Manager's "Create
   test workflow"; presets through `ov resource create --preset` and the
   Model Manager's preset list.

## Consequences

- A preset's starter reproduces the verified pretrained results exactly:
  `node fixtures/pretrained/verify.mjs presets` compares each preset's
  starter workflow with the hand-built verified workflow (classification
  top-5, detections, class areas, 60 OCR lines).
- Model resources with free-form preprocessing are refused on creation and
  description; resources saved before this change keep loading (the
  configuration is checked when it is written, not when it is read).
- SDK 0.11; extensions with a source may add presets and a starter. The
  example extension does both (`second_line`, a tolerance check workflow).

## Open questions

- Batching more than one image per tensor is not a preprocessing option;
  starter workflows run one image.
- A decoder from another extension can be named in postprocessing (it is a
  node type id); its parameters are only checked when the starter compiles.
