# ONNX Runtime: acquisition and verification

Status (2026-12-11, M6.5-C): `ov-onnx` loads the library at run time
through `ort` (ADR 0048) in builds with `--features onnx`, and runs ONNX
models on the CPU execution provider. Verified on Windows x64 locally;
Linux x64 and macOS arm64 run in the CI job `ONNX Runtime`.

## What is pinned

`native/onnxruntime/manifest.json`:
- the version: 1.32.0, Microsoft's official release of 2026-11-13, MIT;
  macOS arm64 is pinned to 1.30.1 instead (Known issues: 1.31.1 and
  1.32.0 give wrong pooling results there);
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
| macos-arm64 | `onnxruntime-osx-arm64-1.30.1.tgz` (1.30.1, see Known issues) | `lib/libonnxruntime.dylib` |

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

## A portable package (Windows x64)

```sh
native/onnxruntime/fetch.sh
(cd apps/desktop && pnpm tauri build --no-bundle --features onnx)
cargo build --release -p ov-cli --features onnx
node native/onnxruntime/package.mjs      # target/package/openvision-windows-x64-onnx
node native/onnxruntime/smoke.mjs        # the package, outside the developer environment
```

- **Contents (60 MiB).** `openvision-studio.exe`, `ov.exe`,
  `onnxruntime.dll` and `onnxruntime_providers_shared.dll` side by
  side; the Visual C++ runtime DLLs that ONNX Runtime and the programs
  need, copied app-local from Visual Studio's redistributable folder
  (`--crt` names another; without one the package says the
  redistributable must be installed); `licences/` with ONNX Runtime's
  MIT licence and `ThirdPartyNotices.txt` and OpenVision's licence;
  `openvision-package.json`: platform, architecture, the ONNX Runtime
  version, source archive and its SHA-256, and every file with its size
  and SHA-256. No `.pdb`, import libraries or headers.
- **Discovery.** The library beside the executable is found without any
  environment variable. Nothing is downloaded at build or run time.
- **Integrity.** Each packaged library has `<library>.sha256`; `ov-onnx`
  hashes the library before loading it and refuses one that no longer
  matches (`check_packaged_digest`). A library named by
  `OV_ONNXRUNTIME` or `ORT_DYLIB_PATH` is the user's choice and is not
  checked. The digest detects a damaged or replaced file; it is not a
  signature and does not protect against someone who can write the
  folder (they can rewrite the record too).
- **Verified on Windows x64 (2026-12-11), `smoke.mjs`, 8 checks.** The
  package copied to a temporary folder, run with an environment holding
  only Windows' own variables (`PATH` = System32; no
  `OV_ONNXRUNTIME`/`ORT_DYLIB_PATH`, no Rust, Node or repository on the
  path), from outside the repository:
  - `ov backends` loads ONNX Runtime from the package folder and its
    self-check passes;
  - `ov test` passes `onnx_inference`, `classify_brightness` and
    `detect_parts`;
  - a copy whose library has one byte changed is refused, with the digest
    mismatch as the reason;
  - the packaged **release** application (no test build; driven through
    WebView2's remote debugging) opens `classify_brightness` and runs it
    on ONNX Runtime: `dark`, 0.96705 as computed by hand.
    The port reaches WebView2 from outside (a release build opens no
    endpoint of its own) through `WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`
    and, in the release workflow (`OV_SMOKE_WEBVIEW2_POLICY=1`), WebView2's
    registry loader override when the variable opens none; the test prints
    what WebView2 was started with (native/release/webview.mjs,
    docs/releasing.md).
- **Not verified.** A machine without the Visual C++ runtime installed
  (this one has it in System32, so the app-local copies were not what
  made it work); an installer (`pnpm tauri build` with bundling) and
  code signing; Windows arm64 and Linux packages (the script supports
  Linux x64/aarch64 but it has not been run there).
- **macOS is refused** by the script. Inference on macOS arm64 with the
  pinned 1.30.1 is verified headless in CI: the pooling self-check passes
  and the ONNX tests and suites pass (ONNX Runtime job, run 48874021806).
  A macOS package is neither implemented nor verified: bundle layout,
  library search paths, signing and notarisation. There is no macOS
  inference distribution. Intel Macs have no official archive.

## Execution providers (ADR 0060)

```sh
node native/onnxruntime/fetch-ep.mjs webgpu   # pinned nuget package, SHA-512 verified
. native/onnxruntime/env.sh                    # also sets OV_ONNXRUNTIME_EP_WEBGPU
cargo run -p ov-cli --features onnx -- backends   # lists webgpu:0
OV=target/debug/ov node fixtures/pretrained/verify.mjs devices
cargo test -p ov-onnx --features runtime --test runtime a_gpu_session
```

- **What.** ONNX Runtime's WebGPU plugin execution provider 0.6.0 (MIT,
  matched to 1.32.0), registered at run time; it reaches the GPU through
  Direct3D 12 on Windows, Vulkan on Linux, Metal on macOS. The official
  runtime package stays the CPU one.
- **Device ids.** `webgpu:0`, … (provider short name, index); `cpu`.
  `ai.infer` chooses with its policy (ADR 0055).
- **All nodes or none.** A non-CPU session is created with CPU fallback
  disabled: a model with a node WebGPU cannot run is refused
  (`device-unsupported-model`); `exact` and `provider` fail, `prefer`
  and `automatic` run it on the CPU and record why.
- **Standard output.** The plugin prints an Agility SDK note when Windows
  Developer Mode is off (the preview Agility SDK is then not used; the
  system's Direct3D 12 is). `ov --json` isolates runs so that stdout
  stays one document; `ov-mcp` registers no plugin.

### Verified on Windows x64, Intel integrated GPU (2026-12-11)

Intel Core Ultra 7 356H, "Intel(R) Graphics", driver 32.0.101.8356,
Developer Mode off. `verify.mjs devices` (36 checks passed)
and `a_gpu_session_runs_every_node_on_the_gpu_or_is_refused`:

- `webgpu:0` is discovered (vendor Intel Corporation) and available.
- **Runs entirely on the GPU, outputs equal to the CPU's:**
  - SqueezeNet 1.0 f32 on three photographs: probabilities within
    7.7e-7 of the CPU's (relative 1.3e-6), identical top-5;
  - the constructed classifier, its QDQ form and `affine_sum`, within
    1e-4 of the CPU's.
- **Refused under `exact`, recorded fallback under `prefer`:** int8
  SqueezeNet, FCN ResNet-50, SSD-MobileNetV1, Mask R-CNN and PP-OCRv5.
  ONNX Runtime assigns some of their nodes to the CPU (it does not say
  which), so with the fallback disabled the session is refused. These
  models do **not** run on this GPU through OpenVision.
- An unknown device (`webgpu:9`) is `device-unavailable`.
- Before building a workflow for a device, ask whether a model runs
  there without running it: `ov backends --check <model> --device webgpu:0`
  prepares a session on exactly that device (exit 0 yes with the
  provider, 1 no with the code, 2 not answerable). On this machine it
  answers yes for SqueezeNet f32 and its feature extractor and
  `device-unsupported-model` for the seven other pretrained resources,
  as above.
- **Not verified:** other GPUs and drivers, Linux (Vulkan) and macOS,
  the CUDA plugin (no NVIDIA hardware), packaging the plugin.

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
