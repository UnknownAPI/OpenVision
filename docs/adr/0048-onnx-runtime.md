# ADR 0048 — ONNX Runtime integration

Status: accepted (2026-12-11, M6.5-C). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§6. Builds on ADR 0046 (tensors) and ADR 0047 (backend SDK).

## Context

OpenVision needs general-purpose ONNX inference on Windows, Linux and
macOS without making ONNX Runtime a requirement of the engine or of
core-only builds. End users must not compile ONNX Runtime, builds and
runs must not download anything, and models are untrusted.

## Alternatives

1. **Rust bindings `ort`.**
   - Maintained (pykeio); `MIT OR Apache-2.0`; version 2.0.0-rc.15 of
     2026-10-19; minimum Rust 1.92.
   - The `load-dynamic` feature loads the ONNX Runtime library at run time
     from a path; nothing is linked. Its build script downloads nothing
     unless `download-binaries` is enabled (checked: with
     `default-features = false` the build fetched only crates).
   - Still a release candidate.
2. **Our own C-API adapter.** That means `unsafe` FFI, which this
   workspace forbids, plus hundreds of bindings to maintain.
3. **`ort` with `download-binaries`, or linking statically.**
   - The first downloads at build time from a host we do not pin.
   - The second makes every build carry ONNX Runtime and its licence
     notices.
4. **The vcpkg port** (`onnxruntime` 1.32.0, built from source). It is
   reproducible, but the build is very large and slow. It stays the
   fallback for a platform without an official archive.

## Decision

Option 1, as follows.

- **Crate.** `ov-onnx` is the extension `openvision.onnx`, depending on
  `ov-core` and `ort`.
  - `ort = "=2.0.0-rc.15"` with `default-features = false` and the features
    `std`, `load-dynamic`, `api-24` and `half`.
  - `api-24` lets any ONNX Runtime from 1.24 on load. `ort` checks the
    library's version when it loads it.
  - The `half` crate (MIT OR Apache-2.0) converts f16 and bf16.
- **Optional.**
  - The `runtime` feature of `ov-onnx` enables `ort`. The applications
    have an `onnx` feature, like `opencv`.
  - Without it the extension declares the capability `onnxruntime`
    unavailable ("built without ONNX Runtime support"), registers no
    backend, and nothing native is linked or loaded. Core-only builds are
    unchanged.
- **Finding the library.** It is loaded once per process, at the first
  use, from an explicit location:
  1. the `OV_ONNXRUNTIME` environment variable, a full path to the
     library file;
  2. `ORT_DYLIB_PATH` (what `native/onnxruntime/env.sh` sets);
  3. the library beside the executable (`onnxruntime.dll`,
     `libonnxruntime.so`, `libonnxruntime.dylib`), as a distribution
     bundles it.

  There is never a bare-name search of `PATH` or the system library
  folders, so a different ONNX Runtime installed on the machine is never
  picked up by accident.
  - The load is contained, and its outcome is kept: a failure makes the
    backend unavailable, with the reason (no file, wrong version, failed
    load).
  - Telemetry is disabled when the environment is created.
  - Developers get the library with `native/onnxruntime/fetch.sh`
    (pinned, checksummed, docs/onnxruntime.md).
- **Backend `openvision.onnx`.**
  - Format `onnx` (suffix `.onnx`).
  - Devices:
    - `cpu` is the CPU execution provider;
    - the execution-provider devices ONNX Runtime reports are listed, and
      in M6.5-C any device other than `cpu` is listed unavailable ("not
      enabled in this build; M6.5-J"). A GPU is never claimed without a
      provider that runs on it.
  - Element types: bool, the integer types, f16, bf16 (through `half`),
    f32, f64. String, sequence, map and optional values are listed as
    unsupported in the schema and refused (`unsupported-model`).
- **Inspection** reads the inputs and outputs from a session committed
  with optimisations disabled, so inspecting never optimises. The
  metadata comes from the model file itself (IR version, opsets,
  producer), parsed by a small protobuf reader in `ov-onnx`: no `onnx` or
  `prost` dependency.
- **External data.**
  - Before ONNX Runtime sees the model, the protobuf reader lists every
    external-data `location` in the graph and its subgraphs.
  - Each file is read through `ModelArtifact::companion` (plain names
    beside the model, ADR 0047) and handed over with
    `with_external_initializer_file_in_memory`.
  - ONNX Runtime never opens a file. A location with a directory, `..` or
    an absolute path is `external-data-refused` before anything is
    loaded.
- **Custom operators.**
  - No custom-operator library is ever registered. A model whose nodes
    use another domain fails at preparation (`unsupported-operator`,
    with ONNX Runtime's message).
  - Loading such libraries is a future, explicit and trusted capability,
    never automatic.
- **Execution.**
  - Inputs are passed as views of the tensors' own contiguous buffers,
    without copying (`TensorRef::from_array_view`). A non-contiguous view
    is made contiguous first; f16 and bf16 are converted.
  - Outputs are copied into new host tensors: ONNX Runtime owns its
    output buffers.
  - The session's threads option sets intra-op threads (0: ONNX Runtime's
    default).
- **Cancellation is `during_run`.**
  - A watcher thread calls `RunOptions::terminate` when the run's token is
    cancelled.
  - ONNX Runtime stops at its next check between kernels; a kernel in
    progress finishes first.
  - A terminated run is `cancelled`, and its outputs are never published
    (ADR 0047).

## Consequences

- **Builds.** Core-only builds have no new dependency. An `onnx` build
  adds `ort`, `ort-sys`, `libloading` (ISC) and `half`; no native library
  at build time.
- **CI.** It fetches the pinned archive per platform, cached by the
  manifest's hash, and runs the ONNX tests on Linux, Windows and macOS.
- **Test models.** They are written by a deterministic generator in
  `ov-onnx` (`examples/make_fixtures.rs`). Expected outputs are worked
  out by hand, never by ONNX Runtime.
- **Unsafe code.** The `unsafe` code is inside `ort` and ONNX Runtime;
  OpenVision's own code stays free of it. In-process native inference is
  not a sandbox (ADR 0047, docs/inference.md).

## Open questions

- `ort` 2.0 stable, and moving to `api-32` features once needed.
- GPU and other execution providers, and the selection policies
  (M6.5-J).
- Memory-mapped external data for large models (M6.5-D/M9).
