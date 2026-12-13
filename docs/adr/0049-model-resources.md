# ADR 0049 — Model resources

Status: accepted (2026-12-11, M6.5-D). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§7. Builds on ADR 0042 (persistent resources) and ADR 0047 (backend SDK).

## Context

A workflow must name the exact model it was validated with. Each model
must carry:
- its identity and version;
- integrity checks;
- provenance and licence;
- labels;
- the configuration its pre- and postprocessing need.

A file name is none of these. External-data files belong to the model
and must be covered by the same integrity check. Editors, CLI users and
agents need typed ports per model without a second graph engine
(ADR 0047, option 4).

## Alternatives

1. **A model registry in the session** (a project database). It means a
   new store beside workflow files. M11 brings project-level packages;
   a registry now would come before them and duplicate them.
2. **The generic resource format of ADR 0042** for the `ai.model` type.
   - Export, inspect and reference already exist in every host.
   - The resource is a JSON description plus the portable artefact and
     its external-data files beside it, each with a SHA-256.
3. **Pinning by path only.** A file replaced in place would change a
   validated workflow silently.

**Generating typed ports.**

4. **A session command that knows `ai.*` nodes.** That breaks invariant 2:
   the session would special-case node types.
5. **An agent tool of `openvision.ai`.** A pure JSON function from a
   model's description to the `EditCommand`s that add a subgraph. It is
   applied like any edit (MCP `edit_workflow`, `ov patch`, the desktop),
   so the engine and session stay generic.

## Decision

Options 2 and 5.

- **`openvision.model` version 1** (`*.ovmodel.json`). It is a resource
  format of `ai.model`, registered by `openvision.ai`. It records:
  - identity: `id` (lowercase, dotted), `version`, `name`, `description`;
  - `task`: classification, detection, segmentation, anomaly, keypoints,
    embedding, ocr or custom;
  - the model format, and `artifact` with its file, bytes and `sha256`;
  - `external_data`: files beside the artefact, each with bytes and
    `sha256`;
  - `labels`;
  - `schema`: the inputs and outputs a backend read when the model was
    described;
  - `preprocessing` and `postprocessing`: JSON objects kept verbatim. Their
    meaning is defined by M6.5-E; this ADR only stores them;
  - `provenance`: source, author, licence, created, imported_from,
    training_data, evaluation, notes.
- **What the format guarantees.**
  - Reading verifies every file's SHA-256 before anything uses it
    (`checksum-mismatch`).
  - The files are held in memory after verification. A backend's
    companion reader serves only the verified external-data files, so a
    file changed after opening is never read.
  - Writing never overwrites the artefact of another version: the
    artefact is stored as `<stem>.<suffix>` beside its description.
  - External-data files keep the names the model refers to, because the
    model addresses them by name.
- **SHA-256** is implemented in `ov-core` (`ov_core::checksum::sha256`),
  dependency-free and tested against the FIPS 180-4 examples.
  `ai.model.load` now records `sha256:…`. The session cache key
  (ADR 0047) therefore names the exact content.
- **`ModelSchema::external_files`** (SDK 0.8.0): the files a model needs
  beside it, as its backend read them. The ONNX backend lists external
  data; the reference backend lists its constants. `openvision.ai` stores
  them without knowing any format.
- **Nodes.**
  - `ai.model.describe` attaches identity, task, labels and provenance to
    a loaded model. It records the schema and external files from a
    backend's inspection, with their checksums.
  - `ai.model.open(path, version, sha256)` is the format's loader. A
    non-empty `version` or `sha256` that differs from the file is
    `model-version-mismatch`: a reference to an exact version stays exact.
  - `ai.model.info` gives identity, version, task, checksum, licence and
    labels.
- **Workflow references.**
  - `reference_resource` (every host) adds `ai.model.open` with the path,
    as for every resource.
  - The agent tool `openvision.ai.model_function` takes the model's description
    (from `inspect_resource` or the main file) and returns the
    `EditCommand`s of a subgraph. The subgraph is named after the model
    and version, and contains:
    - one `core.tensor` input per model input, with the element type and
      dimensions in its description;
    - `ai.model.open` pinned to version and checksum;
    - the tensor-map nodes and `ai.infer`;
    - one output per model output.
  - `ov tool <id>` makes every agent tool callable from the CLI.
- **Upgrading a model** is an explicit edit: changing the path, version
  and checksum of `ai.model.open`, or applying the function for the new
  version beside the old one. Nothing is upgraded silently, and old
  versions stay as files.
- **Status.** The status of a model is derived, never stored:
  - *missing*: `resource-not-found`;
  - *corrupted*: `checksum-mismatch`;
  - *incompatible*: the backend's inspection fails, or the schema
    differs from the recorded one (`model-schema-changed` when opened
    with a backend; since M8.5 only names, types, ranks and fixed lengths
    are compared: what a backend finds out about an open length depends on
    how it prepares the model);
  - *compatible*: it inspects as recorded;
  - *verified*: a test suite passes.

  "Approved" is metadata for later milestones (M10).

## Consequences

- **Every host already has the operations.**
  - Export: `ov resource export`, MCP `export_resource`, the desktop's
    "Save as file".
  - Inspection: `ov resource inspect`, MCP `inspect_resource`.
  - Reference: MCP `reference_resource`, the desktop's "Use a saved file".
  - Import is a small workflow of `ai.model.load` and `ai.model.describe`
    whose output is exported.
- **Memory.** Large models are held in memory once opened; memory-mapped
  artefacts are an open question.
- **Generated functions are ordinary subgraphs.** Their ports are
  `core.tensor`; element types and shapes are checked when they run, by
  the model's schema.

## Open questions

- A project-level index of models and of the workflows that use them (the
  "used by" view of the Model Manager, M6.5-K) needs project files (M11).
  Until then, the desktop lists the models it finds.
- Signatures or approvals of models (M10).
- Memory-mapped artefacts for models of several GiB.
