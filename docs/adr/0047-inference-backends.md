# ADR 0047 — Inference backend SDK

Status: accepted (2026-12-11, M6.5-B). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§6 and §13. Builds on ADR 0046 (tensors).

## Context

Inference runtimes such as ONNX Runtime (M6.5-C), TensorRT, OpenVINO,
remote servers or a Python worker are contributions of extensions. The
engine must not depend on any of them.

A model's inputs and outputs are known only once the model is read: their
names, element types and dimensions, some of them symbolic. The workflow
format needs typed ports, and registered nodes have fixed ports.

Preparing a session is expensive (graph optimisation, device memory), so
sessions must be reused, bounded and released predictably.

## Alternatives

**Where backends come from.**
1. **Host resources** (`RunOptions::resources`), like effects. But a
   backend is a capability of the installation, not a resource of one run.
   Every host would have to wire it, and the catalog could not describe
   it.
2. **Registered contributions** (`Registrar::register_inference_backend`),
   like functions and overlays. Every host gets them by loading the
   extension. The catalog, CLI and MCP list them, and the engine passes
   them to nodes as it passes the overlay definitions.

**Model-dependent ports.**
3. **A registered node whose interface the compiler derives by reading
   the model file.** The compiler would do file input and output and
   depend on resources and backends while validating. Moving or changing
   the file would change the graph's types silently.
4. **A generic node over a map of named tensors (`ai.tensor_map`).** The
   model's schema checks names, element types and shapes when the node
   runs. A typed function per model (a subgraph with one port per model
   input and output, wrapping the generic node) can be generated when a
   model is imported (M6.5-D). Both are ordinary workflow content, so the
   desktop, CLI and MCP need nothing new.

## Decision

Options 2 and 4.

- **`ov_core::inference` (SDK 0.7).** The contract between engine and
  runtime:
  - `InferenceBackend`:
    - `describe()`: the `BackendDescription`, with identity, version, model
      formats with their file suffixes, element types, dynamic shapes and
      batch, quantised models, whether it is remote, and its limitations;
    - `availability()`: installed and loadable, or why not;
    - `devices()`: id, kind, name, provider, memory, whether available;
    - `inspect(model)` → `ModelSchema`;
    - `prepare(model, options)` → `InferenceSession`.
  - `InferenceSession`:
    - `schema()`, plus `execution()`: the device and provider actually
      used;
    - `run(inputs, cancel)`: named tensors in, named tensors out;
    - `cancellation()`: none, between runs, or during a run. Each backend
      states it honestly.
  - Nothing assumes ONNX, Float32, NCHW, one input, one output, fixed
    dimensions, synchronous completion or the same devices for every
    backend.
- **`ModelArtifact`** is the portable model as read:
  - format, bytes, checksum and name;
  - the external-data files it needs, read only through a reader that
    accepts plain file names beside the model (ADR 0042's companion
    rule), so `../` and absolute paths can never escape.

  It is not a session and not a cache entry.
- **`ModelSchema`.**
  - Tensors are specified with an element type (or an unsupported one
    named), and dimensions that are fixed, symbolic (`batch`) or unknown.
  - `check_inputs`: missing, unexpected, element type, rank, fixed
    dimensions, and symbolic dimensions consistent across inputs.
  - `check_outputs` applies the same checks to what a backend returned.

  The node checks both sides with them; it never trusts a backend's
  outputs unchecked.
- **Registration and discovery.**
  - `Registrar::register_inference_backend(Arc<dyn InferenceBackend>)`.
  - `Registry::inference_backends()` gives the set the engine compiles into
    a plan. `ExecContext::inference_backends()` exposes it to nodes: the
    engine passes it on without knowing any backend.
  - `Registry::backend_reports()` calls `describe`, `availability` and
    `devices` inside `catch_unwind`. A panicking backend is reported
    unavailable, never fatal.
  - The catalog lists backends (`Catalog::backends`); so do `ov backends`
    and MCP `search_catalog` with kind `backends`.
- **`openvision.ai`** (new crate `ov-ai`, depending on `ov-core` only)
  provides:
  - the types `ai.model` and `ai.tensor_map`;
  - the node `ai.model.load`. It bounds the file size, records a checksum,
    and confines external data to the model's folder;
  - the node `ai.model.inspect`, giving the schema as `ai.tensor_spec`
    structures;
  - tensor-map nodes;
  - the generic node `ai.infer`.
- **`ai.infer` steps:**
  1. Choose the backend: the one named, or the first available one that
     reads the model's format, in identifier order.
  2. Check the device: the one asked for must exist and be available,
     otherwise `device-unavailable`. In M6.5-B nothing falls back to
     another device; policies with permitted and reported fallback are
     M6.5-J.
  3. Reuse a session, or prepare one.
  4. Check the inputs.
  5. Run.
  6. Check the outputs.
  7. Report the backend, device and provider actually used.
- **Session cache.**
  - Sessions belong to the node instance, which lives across runs. The
    cache key is backend id and version, model checksum, device, threads
    and options.
  - The cache holds at most 4 sessions per node, evicting the least
    recently used. `Node::reset` drops them all. A session is never
    shared between node instances or threads.
- **Errors** have stable codes:
  - `backend-unavailable`, `no-backend-for-format`, `unknown-backend`,
    `device-unavailable`;
  - `invalid-model`, `unsupported-model`, `unsupported-operator`;
  - `missing-model-input`, `unexpected-input`, `input-mismatch`,
    `unexpected-output`;
  - `inference-failed`, `out-of-memory`, `cancelled`.

  A failed inference is an invalid run, never empty outputs.
- **The proof** is a deterministic reference backend in the example
  extension (`example.reference`). It runs a tiny JSON program of
  elementwise and reduction steps: two named inputs, two outputs, a
  symbolic batch dimension, and an unavailable device. It is labelled
  everywhere as not being neural-network inference.

## Consequences

- **The engine stays generic.** Its only new knowledge is a set of opaque
  backends to hand to nodes, as with overlays. An engine test checks that
  a node sees the backends of the registry the workflow was compiled
  with.
- **Adding a runtime** is an extension that registers a backend. Nothing
  in the hosts changes.
- **Typed per-model ports** come from generated functions (M6.5-D). Until
  then, workflows use tensor maps explicitly.
- **No outside access at run time.** Discovery and execution never reach
  the network. A remote backend (M6.5-J, contract level) must declare
  `remote` and is chosen only explicitly.
- **SDK version.** It becomes 0.7.0.

## Open questions

- Several model files in one model (memory banks, separate pre- and
  postprocessing graphs) come with model resources (M6.5-D). The artifact
  allows companion files already.
- Asynchronous, batched or streamed execution, and device tensors flowing
  between two inference nodes without a host copy (M9, M17).
- Session sharing between node instances that use the same model, which
  would save memory.
