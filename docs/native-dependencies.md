# Native dependencies and packaging

What a build of OpenVision needs from outside Rust, for developers and for
the people who install it, and how that is kept reproducible. Today the
only native dependency is OpenCV, and it is optional
([ADR 0034](adr/0034-opencv-integration.md), [opencv.md](opencv.md)).
Status words: **verified** (measured, with the evidence named), **planned**
(decided, not built), **open**.

## Two kinds of installation

| | Core-only (default) | With OpenCV |
| --- | --- | --- |
| Nodes | everything except `opencv.*` | everything |
| A workflow with OpenCV nodes | opens, is reported (`capability-unavailable`) and saved intact ([ADR 0035](adr/0035-unavailable-extensions-and-capabilities.md)) | runs |
| Developer needs | Rust, Node/pnpm for the desktop | in addition: a C++ toolchain, CMake, libclang, vcpkg, the pinned OpenCV build |
| End user needs | the application | the application and the C++ runtime it imports (below) |

OpenCV is never mandatory: the default build, CI's headless and desktop
jobs, and the Linux container build without it (CI run 48500844155).

## Developer build requirements (verified on Windows)

| Tool | Version verified | Why | Pinned where |
| --- | --- | --- | --- |
| MSVC (Visual Studio C++ workload) | 14.51 (VS 2026) locally; 14.52 on `windows-latest` | compiles OpenCV and links | — (the runner's) |
| CMake | 4.4.4 locally | vcpkg builds OpenCV with it | — |
| LLVM / libclang | 23.1.7 | the `opencv` crate generates its bindings with libclang at build time; the MSVC headers refuse a Clang older than 22 (STL1000); `windows-latest` has 20.1.8 | CI: `OV_LLVM_VERSION` and `OV_LLVM_SHA256`, the official release archive checked against the digest GitHub publishes, cached by both |
| vcpkg | baseline `c36b16e186507d561b18f6034d98639ec123cfda` | builds OpenCV and its dependencies | `native/opencv/vcpkg.json` (`builtin-baseline`) |
| OpenCV | 4.14.0 | the library | the same manifest |
| `opencv` crate | 0.102.0 | Rust bindings | `Cargo.lock` |

`native/opencv/env.sh` points the build at exactly this OpenCV
(`OPENCV_INCLUDE_PATHS`, `OPENCV_LINK_PATHS`, `OPENCV_LINK_LIBS`), so no
other OpenCV on the machine can be picked up by accident.

## Reproducibility, versions and checksums

- **Versions**: the vcpkg baseline fixes the version of every port
  (OpenCV, zlib, quirc and vcpkg's own helpers); `Cargo.lock` fixes the
  crates, with their registry checksums.
- **Checksums of sources**: vcpkg checks the SHA-512 of every source archive
  it downloads against the port at the baseline; a changed upstream archive
  fails the build. This is vcpkg's guarantee, not one OpenVision adds.
- **Binary cache**: CI caches the installed tree under a key made of the
  triplet and the hash of `vcpkg.json`; changing the manifest (version,
  features, baseline) rebuilds. The cache is saved right after the build, so
  a later failing step does not throw it away.
- **Not yet pinned**: the MSVC and CMake versions of the runner; the
  checksum of the built libraries is not recorded (open: record
  `SHA256` of the installed `lib/*.lib` in CI's log for comparison between
  runs).

## Static or dynamic

Chosen: **static OpenCV with the dynamic C runtime** (triplet
`x64-windows-static-md`). Measured on Windows, debug builds of `ov`
(`dumpbin /dependents`, December 2026):

| Build | Size | DLLs imported besides Windows system DLLs |
| --- | --- | --- |
| core-only `ov.exe` | 15.4 MB | `VCRUNTIME140.dll` and the universal C runtime (`api-ms-win-crt-*`) |
| `ov.exe` with OpenCV | 26.2 MB | in addition `MSVCP140.dll`, `VCRUNTIME140_1.dll`, `CONCRT140.dll` (OpenCV's parallel backend uses the Concurrency Runtime), `ole32.dll` |
| `openvision-studio.exe` with OpenCV | 39.1 MB | the same C++ runtime DLLs, plus the system DLLs of the web view shell |

No `opencv_*.dll` is needed: OpenCV is inside the executable. **Static
linking does not remove every runtime dependency**: a build with OpenCV
needs the Microsoft Visual C++ runtime (`MSVCP140`, `VCRUNTIME140_1`,
`CONCRT140`), which a core-only build does not. Release sizes are not
measured yet.

Why not dynamic OpenCV: a set of `opencv_*.dll` files would have to be
found at run time (next to the executable or on `PATH`), versioned with the
application, and could be replaced by another OpenCV on the machine.
Static linking keeps one file per program and makes the OpenCV version part
of the build.

## Runtime library discovery

- OpenCV: nothing to discover (static).
- The C++ runtime on Windows: from the system (installed by the Visual C++
  Redistributable) or app-local copies next to the executable, which
  Windows loads first. **Planned** for the Windows package: ship the
  runtime with the installer (the Visual C++ Redistributable merge module
  or app-local DLLs, which Microsoft permits redistributing) so that users
  install nothing else.
- Linux and macOS: nothing beyond the system's C and C++ runtimes. Measured
  on the CLI built with `--features opencv` in CI run 48512470659 on
  `e34b72a` (OpenCV 4.14.0 static from vcpkg):
  - ubuntu-latest (`x64-linux`), `ldd target/debug/ov`: `linux-vdso`,
    `libstdc++.so.6`, `libgcc_s.so.1`, `libm.so.6`, `libc.so.6`, the
    loader. No OpenCV, zlib or libclang library.
  - macos-latest (`arm64-osx`), `otool -L target/debug/ov`:
    `/usr/lib/libc++.1.dylib`, `/usr/lib/libiconv.2.dylib`,
    `/usr/lib/libSystem.B.dylib` (all part of macOS).
  libclang is needed only while building (the binding generator): from
  apt's `libclang-dev` on Linux (the newest `/usr/lib/llvm-*/lib` with
  `libclang.so`), from Xcode on macOS; `native/opencv/env.sh` puts its
  directory on the loader path.

## Packaging per platform

| Platform | Core-only | With OpenCV |
| --- | --- | --- |
| Windows | Tauri bundle (NSIS/MSI) | the same bundle from a build with `--features opencv,onnx` and the licence notices (below); the C++ runtime only in the portable folder |
| Linux | Tauri bundle (deb/rpm/AppImage) | the `x64-linux` manifest builds statically and the CLI's runtime dependencies are the system's only (measured above) |
| macOS | Tauri bundle (app/dmg) | `arm64-osx` builds statically, runtime dependencies are part of macOS (measured above); Intel (`x64-osx`) untried |

`.github/workflows/release.yml` builds both columns on every platform, the
OpenCV one together with ONNX Runtime as the `full` variant, and
smoke-tests the contents of each bundle ([releasing.md](releasing.md)); the
applications are driven only on Windows. A release is offered in two variants
per platform with the same version number. Which variant a user runs is visible
in the catalog (the capability `opencv`, available or not) and in the
extension's description.

## Licence notices

A build with OpenCV contains, statically linked: OpenCV (Apache-2.0, with
BSD-style notices for bundled code: SoftFloat, KAZE/AKAZE and others,
collected by vcpkg in `share/opencv4/copyright`), quirc (ISC), zlib (zlib
licence) and the `opencv` crate (MIT). A full release package carries
these `copyright` files from the install tree in `licences/opencv/` and
combined in `licences/THIRD-PARTY-NOTICES.txt`
(`native/release/release.mjs stage`); a core-only package does not carry
them.
Crate licences are listed in [development.md](development.md).

## Optional modules and contrib

The manifest enables only `calib3d`, `fs`, `intrinsics`, `quirc`, `thread`
on top of OpenCV's core modules (no DNN, G-API, GUI, image codecs or video
I/O libraries); the crate is built with `imgproc`, `calib3d`,
`features2d`, `flann`, `objdetect`, `photo` and `video`, and each
new node family adds the module it needs (feature of the `opencv` crate and,
where necessary, of the port). **contrib** (`opencv_contrib`: ximgproc,
xfeatures2d …) is not built: its modules have mixed licences and some
(e.g. parts of `xfeatures2d`) were patent-encumbered; each would be added
with its own licence review. Open.

## Accelerated backends

Not built. OpenCV's own CUDA/OpenCL paths, and inference backends (ONNX
Runtime, TensorRT) of later milestones, would be further capabilities of
their extensions (ADR 0035), each its own build variant, never a
requirement of the core.

## Minimal runtime distribution

**Planned** with the standalone runtime (Milestone 10): a headless `ov`
built with only the extensions and OpenCV modules a deployed workflow
uses. The pieces are in place: optional extensions, `requires` in workflow
files to know which ones a workflow uses, and capabilities to check a
target installation before deployment.
