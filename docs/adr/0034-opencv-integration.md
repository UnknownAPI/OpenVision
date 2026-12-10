# ADR 0034: OpenCV integration

Status: accepted (Milestone 6, increment M6-A; first node). Details that
later increments decide are listed under open questions.

## Context

Milestone 6 (specifications/m6-classical-vision.md §4) makes comprehensive
classical vision a standing requirement and OpenCV its main source. The
engine must stay independent of OpenCV: OpenCV is optional, ordinary
workflows must not need it, and its nodes register through the public
extension contract like any other. The strategy must be reproducible, say
which versions and licences it rests on, and scale to most of OpenCV's
operations later (a coverage inventory and generated nodes).

Facts checked on 2026-12-10:

- OpenCV 4.14.0 is the version of the `opencv4` port at vcpkg baseline
  `c36b16e186507d561b18f6034d98639ec123cfda` (2026-12-10). OpenCV is under
  Apache-2.0 since 4.5.0.
- The `opencv` crate (opencv-rust, github.com/twistedfall/opencv-rust),
  latest version 0.102.0, MIT licence, Rust ≥ 1.88, supports OpenCV 4.x and
  5.x (3.4 deprecated) on Linux, macOS and Windows. It generates its
  bindings at build time with libclang from the installed OpenCV headers,
  and finds OpenCV through pkg-config, CMake, vcpkg or explicit variables
  (`OPENCV_LINK_LIBS`, `OPENCV_LINK_PATHS`, `OPENCV_INCLUDE_PATHS`). Each
  OpenCV module is a cargo feature (all on by default).
- Development machine: Windows 11, Visual Studio 2026 (MSVC 14.51), LLVM
  23.1.7 and CMake 4.4.4 installed for this with the owner's approval.

## Alternatives

1. **The `opencv` crate** against an OpenCV built by vcpkg (or the
   system's). Broad coverage at once (every module the build has), the
   bindings follow the headers, maintained since 2015. Costs: libclang at
   build time, a slow first build (binding generation), a large dependency
   whose API changes between minor versions.
2. **A narrow C/C++ layer of our own** (`cc` or `cxx`) around the
   functions we use. Small and stable, but every operation needs
   hand-written C++ and FFI glue; that cannot reach broad coverage, and
   `unsafe` FFI is forbidden in this workspace (it would have to live in a
   separate crate outside its lints).
3. **Pure Rust** (`imageproc` and others). No native build, but a small
   fraction of OpenCV's operations and different results; not "OpenCV
   coverage". Remains the right choice for the core and std nodes.
4. **A separate OpenCV process** (Python or C++ worker over IPC). Isolates
   crashes, but adds a runtime, serialization of images and deployment of
   a second program; production must work offline and simply.

How OpenCV itself is obtained: system packages (versions differ per
machine and distribution), the official Windows binaries (Windows only, a
DLL per build, not pinned by anything in the repository), or **vcpkg in
manifest mode with a pinned baseline** (one version on Windows, Linux and
macOS, built from source, static libraries possible, features chosen per
module).

## Decision

- **Bindings:** the `opencv` crate (alternative 1), `default-features =
  false` with only the modules a node uses (now `imgproc`; `core` is always
  there). Pinned in Cargo.lock.
- **Library:** OpenCV 4.14.0 from vcpkg, manifest `native/opencv/vcpkg.json`
  with the baseline above, triplet `x64-windows-static-md` on Windows
  (static libraries, dynamic CRT: no OpenCV DLL to ship). Port features:
  `calib3d`, `fs`, `intrinsics`, `quirc` (QR codes), `thread`; no DNN, G-API,
  GUI or image codecs (OpenVision loads images itself). Later increments add
  modules by changing the manifest, reviewed like any dependency change.
- **Packaging:** a new extension crate `ov-opencv` that depends on
  `ov-core` and, behind its `native` feature, on `opencv`. Without the
  feature it registers no nodes and its manifest says how to enable them;
  the applications (`ov`, the MCP server, the desktop) always load it and
  enable the backend with their own `opencv` feature. Default builds, CI's
  headless jobs and the Linux container need no OpenCV.
- **Boundary:** nothing of OpenCV crosses the extension: no `Mat`, pointer
  or native object in a value, a port type or a workflow file. Images are
  lent to OpenCV read-only (borrowed without a copy when their rows are
  contiguous, copied once otherwise) and every result is a new image
  `derived_from` its input, so frames and mappings carry over. Errors raised
  by OpenCV become node errors of kind `processing` with the code
  `opencv-error`; invalid parameters are refused before OpenCV is called,
  with their own codes.
- **Identifiers:** `opencv.<module>.<operation>` (e.g.
  `opencv.imgproc.canny`), stable and independent of display names.

## Consequences

- Building with OpenCV needs libclang (`LIBCLANG_PATH`), a C++ toolchain
  and the vcpkg build (about half an hour the first time on the
  development machine; cached afterwards). docs/opencv.md gives the steps.
- One build of OpenCV per platform and triplet; CI jobs with OpenCV need a
  vcpkg binary cache to stay practical (not yet set up).
- The extension's licence (Apache-2.0) and OpenCV's (Apache-2.0) are
  compatible with the project's; the `opencv` crate is MIT.
- `unsafe` stays forbidden in our code: the crate's own FFI is in the
  dependency.

## Open questions

- Linux and macOS: the same manifest is expected to work (vcpkg triplets
  `x64-linux`, `arm64-osx`); not yet built. One platform building is no
  proof of portability.
- Contrib modules (ximgproc, xfeatures2d, …): the vcpkg `contrib` feature
  brings all of them; whether to take it whole or build selected modules.
- Generated nodes: the `opencv` crate's binding generator gives
  declarations to build the coverage inventory and node generator from;
  not decided yet.
- CI with OpenCV: a Windows job with a vcpkg binary cache, then Linux.
- Zero-copy is measured for borrowed inputs only; outputs are copied once
  out of OpenCV's matrix.
