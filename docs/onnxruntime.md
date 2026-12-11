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

- **GlobalAveragePool on macOS arm64** (ONNX Runtime 1.32.0, CPU,
  observed in CI on 2026-12-11).
  - For a 128 × 96 non-uniform image, GlobalAveragePool returned 20/255
    (the background value). ReduceMean over the same axes returned the
    correct 55/255.
  - Linux x64 and Windows x64 were correct.
  - The cause inside ONNX Runtime has not been investigated.
  - The constructed classifier uses ReduceMean.
  - `image_means_agree_with_the_hand_value_on_a_non_uniform_image` still
    checks GlobalAveragePool on the other platforms. On macOS arm64 it
    prints the value instead.
  - A model that uses GlobalAveragePool should be validated with its own
    reference outputs on that platform before it is trusted there.
