# ONNX Runtime: acquisition and verification

Status (2026-12-11, M6.5-C): `ov-onnx` loads the library at run time
through `ort` (ADR 0048) in builds with `--features onnx`, and runs ONNX
models on the CPU execution provider. Verified on Windows x64 locally;
Linux x64 and macOS arm64 run in the CI job `ONNX Runtime`.

## What is pinned

`native/onnxruntime/manifest.json`:
- the version: 1.32.0, Microsoft's official release of 2026-11-13, MIT;
- the CPU archive per platform, with its size and SHA-256.

The digests are the ones GitHub records for the release assets (REST API,
`repos/microsoft/onnxruntime/releases/tags/v1.32.0`). They were copied on
2026-12-11.

| Platform | Archive | Library |
| --- | --- | --- |
| windows-x64 | `onnxruntime-win-x64-1.32.0.zip` | `lib/onnxruntime.dll` |
| windows-arm64 | `onnxruntime-win-arm64-1.32.0.zip` | `lib/onnxruntime.dll` |
| linux-x64 | `onnxruntime-linux-x64-1.32.0.tgz` | `lib/libonnxruntime.so` |
| linux-aarch64 | `onnxruntime-linux-aarch64-1.32.0.tgz` | `lib/libonnxruntime.so` |
| macos-arm64 | `onnxruntime-osx-arm64-1.32.0.tgz` | `lib/libonnxruntime.dylib` |

The 1.32.0 release has no macOS x86_64 archive. Intel Macs are not
covered by this manifest.

## Fetching

```sh
native/onnxruntime/fetch.sh            # this platform; or pass e.g. linux-x64
. native/onnxruntime/env.sh            # sets ORT_DYLIB_PATH
```

`fetch.sh` works as follows:
1. It downloads the archive from the GitHub release, only when run, and
   keeps it in `native/onnxruntime/dist/archives/`.
2. It checks the archive's size and SHA-256 against the manifest. A
   mismatch removes the archive and exits with code 2.
3. It unpacks the archive to `native/onnxruntime/dist/<platform>/`.

`dist/` is ignored by git. Nothing in a build or a run downloads anything
(spec §6, "Downloads").

## Verified on Windows x64 (2026-12-11)

- **Archive.** Fetched in 23 s. Its size and SHA-256 matched the
  manifest. A copy with one changed byte hashes differently.
- **Version.** `VERSION_NUMBER` is 1.32.0, and `onnxruntime_c_api.h`
  defines `ORT_API_VERSION 32`.
- **Exports.** `onnxruntime.dll` exports `OrtGetApiBase` (`llvm-objdump
  -p`).
- **Dependencies.** Windows system DLLs, `dxgi.dll`, `dbghelp.dll` and the
  Visual C++ runtime (`MSVCP140`, `MSVCP140_1`, `VCRUNTIME140`,
  `VCRUNTIME140_1`). An end-user installation therefore needs the Visual
  C++ 2015–2022 redistributable, or must ship those DLLs.
- **Size.** 486 MB unpacked, of which 448 MB is debug symbols (`.pdb`). A
  distribution ships the DLLs, `LICENSE` and `ThirdPartyNotices.txt`,
  not the symbols.

Loading and running through `ort` 2.0.0-rc.15 (built against API 24) is
verified on Windows x64 (`crates/ov-onnx/tests/runtime.rs`). Linux and
macOS through CI; Windows arm64 is not verified.

## Building and running with ONNX Runtime

```sh
native/onnxruntime/fetch.sh
. native/onnxruntime/env.sh                    # ORT_DYLIB_PATH
cargo run -p ov-cli --features onnx -- backends
cargo run -p ov-cli --features onnx -- test examples/onnx-inference/onnx_inference.ovtest.json
cargo test -p ov-onnx --features runtime
```

- **Where the library is looked for.** In this order:
  1. `OV_ONNXRUNTIME` (a full path);
  2. `ORT_DYLIB_PATH`;
  3. beside the executable.

  There is never a search of `PATH` or the system library folders.
- **Version.** `ort` refuses a library older than 1.24. It does not expose
  the exact version without `unsafe`, so the backend reports "≥ 1.24" and
  the build's commit (`fab30a4` for the pinned 1.32.0 archive).
- **Without `--features onnx`.** The capability `onnxruntime` is declared
  unavailable and an `.onnx` model gives `no-backend-for-format`.

## Alternatives kept open

The vcpkg port `onnxruntime` 1.32.0 builds from source with a large
dependency tree. It is the reproducible-from-source option, should a
platform lack an official archive. ADR 0048 decides between them.

## Known issues

- **Pooling on macOS arm64 (ONNX Runtime 1.31.1 and 1.32.0).** Found in
  CI on 2026-12-11, characterised with
  `crates/ov-onnx/tests/pool_probe.rs` and
  `.github/workflows/onnxruntime-diagnostics.yml` (M6.5-M).
  - **Affected:** the official `onnxruntime-osx-arm64` archives of 1.31.1
    and 1.32.0 (SHA-256 2e1344a1… and 8ddca23f…), on GitHub's Apple M1
    and M2 Pro virtual runners (macOS 26, Darwin 25.6). GlobalAveragePool
    and GlobalMaxPool return a wrong value for every input larger than
    1 × 1: for 8 × 8 and larger it is the first spatial element, for
    7 × 7 another wrong value.
  - **Every configuration:** all five graph optimisation levels (including
    none: it is the kernel, not the NCHWc layout transformation), one and
    the default number of threads, 1 to 64 channels, f32.
  - **Not affected:** ReduceMean over the same axes and the same input (so
    OpenVision's tensor layout and the binding pass the data correctly);
    the macOS arm64 archives of 1.28.3 and 1.30.1; Linux aarch64
    (Neoverse-N2 and V3) with 1.28.3 to 1.32.0; Windows x64 and Linux x64
    with 1.32.0. 1.31.0 was not tested; no official osx-x86_64 archive
    exists for these releases.
  - **Upstream:** no matching ONNX Runtime issue was found on 2026-12-11;
    the release notes of 1.31.0 mention ARM64 NEON NCHWc kernel changes.
    The defect is in the native runtime, not in OpenVision or `ort`.
  - **Resolution.**
    1. `manifest.json` pins macOS arm64 to 1.30.1, verified by the same
       probe; the other platforms stay on 1.32.0.
    2. The backend runs a self-check of GlobalAveragePool, GlobalMaxPool,
       AveragePool and MaxPool (`fixtures::pooling_self_check`, values
       computed independently in f64) the first time it prepares a model,
       at two optimisation levels. A model that uses an operator which
       failed is refused with `runtime-defect`, naming the operator and
       what the runtime gave; `ov backends` shows the result. A user who
       points `OV_ONNXRUNTIME` at a defective runtime therefore gets an
       invalid run, never a wrong prediction that looks valid.
       `a_global_average_pool_model_is_right_or_refused` checks this on
       every runtime of the diagnostics matrix. The first version of the
       self-check used only a model with a fixed `[1, 2, 9, 9]` input and
       did **not** detect the defect on macOS arm64 with 1.32.0 (the
       diagnostics run of `6d372ec` failed that test: the runtime ran and
       gave wrong values). The self-check now also runs the probe model
       itself, whose spatial size is symbolic, at 1×3×8×8 and 1×1×7×7;
       which of the two differences (symbolic shape or size) matters is not
       established.
    3. Other operators are not covered by the self-check: a model should
       still be validated with its own reference outputs on a new platform
       (fixtures/pretrained).
  - The classifier example keeps ReduceMean; the GlobalAveragePool test
    asserts on every platform again.
