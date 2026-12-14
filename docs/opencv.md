# OpenCV

OpenCV-backed nodes come from the extension `openvision.opencv` (crate
`ov-opencv`). It is optional: the engine knows nothing about OpenCV, and a
default build has no native dependency. Decision and alternatives:
[ADR 0034](adr/0034-opencv-integration.md). Milestone:
[specifications/m6-classical-vision.md](specifications/m6-classical-vision.md).

## What is there

| Node | Inputs | Output | Notes |
| --- | --- | --- | --- |
| `opencv.imgproc.canny` — Canny Edges | `image` (Gray8), `low_threshold` (50), `high_threshold` (150), `aperture` (3: 3, 5 or 7), `l2_gradient` (false) | `edges`: Gray8 mask, 255 on edges | `cv::Canny`; keeps the input's frame, origin and source |

The table shows one node as an example; `ov nodes` in a build with OpenCV and
[opencv-coverage.md](opencv-coverage.md) list all. The machine-readable
inventory is `crates/ov-opencv/coverage.json` (see below).

### Calibration (M7)

| Node | Calls |
| --- | --- |
| `opencv.calib3d.find_chessboard` | `findChessboardCornersSB`, then `cornerSubPix` |
| `opencv.calib3d.find_circles` | `findCirclesGrid` |
| `opencv.objdetect.find_charuco` | `aruco::CharucoDetector` |
| `opencv.calib3d.calibrate_camera` | `calibrateCamera` |

They use the types of `openvision.calibration`, which is therefore loaded
first. The detectors take part in the Calibration Studio; the estimation gives
a camera to compare with and no calibration to measure with. OpenCV's first
pixel centre is (0, 0), ours (0.5, 0.5): the adapters convert.

Results of both implementations on the same inputs:
[calibration.md](calibration.md#accuracy).

### Arrays and photographs (M7)

`opencv.core.reduce` (rows or columns as a list of numbers),
`opencv.imgproc.convolve` (a `std.matrix` with odd sides up to 101 as
kernel), `opencv.imgproc.gabor_kernel`, `opencv.photo.denoise`, `opencv.photo.edge_preserving`,
`opencv.photo.inpaint`. What inpainting fills in is made up: never measure it.

### A model of the background (M9)

`opencv.video.background` learns what a fixed camera sees when nothing
happens and marks what is different. It keeps what it learned from run to run
(`docs/opencv-node-generation.md`, "Operations that keep state").

## Builds with and without OpenCV

| Build | OpenCV nodes | Needs |
| --- | --- | --- |
| default (`cargo build`, CI's headless jobs, the Linux container) | none; the extension is listed, says *"Built without OpenCV: registers no nodes"* and declares the capability `opencv` unavailable with the node types it would bring | nothing native |
| `--features opencv` on `ov-cli`, `ov-mcp` or `ov-desktop` (`native` on `ov-opencv`) | all; the extension says *"Calls OpenCV 4.14.0."* | OpenCV, libclang, a C++ toolchain |

A workflow that uses an OpenCV node in a build without OpenCV is reported
with `capability-unavailable` on that node (`missing`: extension
`openvision.opencv`, capability `opencv`, the reason), is not run, and is
never changed or saved differently: open it in a build with OpenCV and it
runs. In an installation without the extension at all, the workflow's
`requires` lets the diagnostic (`extension-missing`) name it. This is the
generic mechanism of [ADR 0035](adr/0035-unavailable-extensions-and-capabilities.md),
not an exception for OpenCV.

The applications load the extension in both cases; `ov nodes`, MCP
`search_catalog` (`kind: extensions`) and the desktop's status bar show it.

## Building with OpenCV (Windows, verified)

Verified on Windows 11 with Visual Studio 2026 (MSVC 14.51), LLVM 23.1.7,
CMake 4.4.4, vcpkg at baseline `c36b16e` (2026-12-10).

1. Install LLVM (libclang) and CMake, e.g. `winget install LLVM.LLVM` and
   `winget install Kitware.CMake`; a Visual Studio with the C++ workload.
2. Get vcpkg and build the pinned OpenCV (about 4 minutes on the
   development machine; static libraries, dynamic CRT):

   ```sh
   git clone https://github.com/microsoft/vcpkg ~/vcpkg && ~/vcpkg/bootstrap-vcpkg.bat -disableMetrics
   cd native/opencv
   ~/vcpkg/vcpkg install --triplet x64-windows-static-md \
       --x-install-root="$HOME/vcpkg/installed-openvision"
   ```

   `native/opencv/vcpkg.json` pins every version through its
   `builtin-baseline`: OpenCV 4.14.0 with `calib3d`, `fs`, `intrinsics`,
   `quirc`, `thread` (no DNN, G-API, GUI or image codecs).
3. Point the build at it and build (Git Bash):

   ```sh
   . native/opencv/env.sh        # LIBCLANG_PATH, PATH, OPENCV_* variables
   cargo test -p ov-opencv --features native
   cargo run -p ov-cli --features opencv -- run examples/opencv-edges/opencv_edges.ovflow.json -i image_path=part.pgm
   cargo build -p ov-cli --features opencv
   cd apps/desktop && pnpm tauri build --debug --no-bundle --features opencv && pnpm e2e:opencv
   ```

   `env.sh` sets the three `OPENCV_*` variables explicitly, so the build
   links exactly this OpenCV and never one it happens to find. The link
   list is static `opencv_photo4`, `opencv_objdetect4`, `opencv_calib3d4`, `opencv_features2d4`, `opencv_flann4`,
   `opencv_video4`, `opencv_imgproc4`, `opencv_core4`, `libzs` (zlib),
   `quirc` and `ole32` (Windows). The `opencv` crate binds those eight modules
   (M6-F added calib3d, features2d, flann and video for features, matching and
   registration; M7 objdetect and photo); the others in the build are not bound. The first build generates the bindings with libclang
   (about a minute); later builds reuse them.

Linux and macOS: the same manifest is expected to work with the triplets
`x64-linux` and `arm64-osx`, but has not been built; the link list will
differ. Not claimed until verified.

## Rules at the boundary

- Nothing of OpenCV leaves the extension: no `Mat`, pointer or native
  object in a value, a port type or a workflow file.
- Images are immutable. An input is lent to OpenCV read-only: borrowed
  without a copy when its rows are contiguous, copied once when they are
  padded. A result is copied once out of OpenCV's matrix into a new image.
- Every image result is `derived_from` its input (pixel-preserving nodes
  keep frame, origin and source); transforming nodes will record their
  mapping as the std nodes do.
- Formats are never converted silently: a node that needs Gray8 refuses
  other formats with `unsupported-pixel-format` and names the conversion
  node.
- Parameters are checked before OpenCV is called, with their own codes;
  what OpenCV itself raises becomes `opencv-error` (kind `processing`).
- Identifiers are `opencv.<module>.<operation>`.

## Colour and statistics conventions (M6-I)

Colour images are `rgb8` or `rgba8`, red first; every list a node returns
per channel (Channel Statistics' means and deviations, White Balance's
gains) is in that order, alpha last. Colour spaces other than RGB are one
`gray32f` field per channel, never packed into 8 bits.

| Node | Formats | Result | Refusals |
| --- | --- | --- | --- |
| Channel Statistics | gray8, gray16, gray32f, rgb8, rgba8; optional gray8 mask | mean and population deviation per channel, pixel count | `empty-mask`, `size-mismatch`, `frame-mismatch` |
| Threshold in Mask | gray8 and a gray8 mask | gray8 mask, 0 outside the mask; the level used | `empty-mask`, `invalid-threshold`, placement codes |
| Lookup Table | gray8, rgb8, rgba8 | same format, every channel through one table | `invalid-table` (256 integers 0–255) |
| White Balance | rgb8; optional neutral reference mask | rgb8 rounded and saturated; gains | `empty-mask`, `dark-reference` |
| Colour Distance | rgb8 | gray32f: ΔE 1976 (Lab, D65, L 0–100) or RGB distance in 0–255 units | `invalid-colour` |

Every image result keeps the input's size, frame and source; masks must
have the image's size and placement. Other formats are refused with
`unsupported-pixel-format`. Tests: `crates/ov-opencv/tests/imaging.rs`
(values computed by hand, every accepted format, frames kept, refusals).
Gray-world balance assumes the scene averages to grey; with a coloured part
filling the image, give a neutral reference instead.

## Coverage inventory

`crates/ov-opencv/coverage.json` lists, for the OpenCV version linked, the
modules of the build and each operation with its OpenVision node and
status (`supported`, `planned`, `unavailable`, …). A test
(`the_inventory_matches_the_registered_nodes`) fails when a supported entry
has no registered node or a registered node is missing from the inventory.
The inventory grows with each increment; it does not yet list every
OpenCV function, and its statistics count operations, not overloads.

## Licences

`ov-opencv` is Apache-2.0. The `opencv` crate is MIT. OpenCV is Apache-2.0
and includes code under BSD-style licences (SoftFloat, KAZE, AKAZE and
others, listed in vcpkg's `share/opencv4/copyright`); quirc is ISC; zlib
is under the zlib licence. A build with OpenCV links them statically: a
distributed binary must carry these notices. All are compatible with the
project's licence.
