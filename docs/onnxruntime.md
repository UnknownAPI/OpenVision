# ONNX Runtime: acquisition and verification

Status (2026-12-11): the native library is **fetched and checked only**.
No OpenVision crate loads or links it yet. The binding and the backend come
with M6.5-C and ADR 0048 ([specifications/m6.5-deep-learning-inference.md](specifications/m6.5-deep-learning-inference.md), section 13).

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

Not yet verified: Linux, macOS, Windows arm64. Loading the library,
running a model, and compatibility with the `ort` crate are also
unverified: `ort` 2.0.0-rc.15 targets C API 31, while 1.32.0 provides 32.

## Alternatives kept open

The vcpkg port `onnxruntime` 1.32.0 builds from source with a large
dependency tree. It is the reproducible-from-source option, should a
platform lack an official archive. ADR 0048 decides between them.
