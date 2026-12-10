# Milestone 6 acceptance review

Review of the 80 criteria of [specifications/m6-classical-vision.md](specifications/m6-classical-vision.md)
on branch `claude/m6-classical-vision` (draft PR #5), 2026-12-10. The
evidence of each criterion is its row in [roadmap.md](roadmap.md) (M6
table); this page summarises the state, what is verified where, and what
remains. Nothing here is a claim of industrial accuracy or robustness: the
evaluations use synthetic images with ground truth.

## Status of the criteria

| Status | Count | Criteria |
| --- | ---: | --- |
| done | 50 | 1–12, 14–16, 18, 24, 28, 30, 34–40, 43, 52, 54–61, 64, 66–73, 75, 77–80 |
| done (headless) | 10 | 41, 42, 44–51 — implemented and tested through the engine, CLI and MCP; not every tool is driven in the desktop |
| done (synthetic) | 2 | 63, 65 — rendered images with ground truth, not real industrial images |
| partial | 18 | 13, 17, 19–23, 25–27, 29, 31–33, 53, 62, 74, 76 |

### What the partial criteria lack

- **OpenCV operation families (17, 19–23, 25–27, 29, 31–33).** The
  families exist, generated or adapted, tested on three platforms; each row
  names what is still open (for example per-channel statistics, Luv/XYZ/Bayer
  colour, kernels larger than 3 × 3, multichannel thresholds, DCT, remap and
  borders, region growing, calibrated blob outputs, a desktop scenario for
  features, a fixture from a registration). OpenCV coverage is a permanent
  requirement (product-vision.md); `docs/opencv-coverage.md` lists what is
  generated, adapted, awaiting type support, planned, excluded and not yet
  assessed.
- **13 Manual adapter overrides:** no template for stateful algorithms.
- **53 Raster overlays:** masks, label images and fields are raster
  overlays (segmentation and raster scenarios); the masks of the M6-H tools
  are images shown in the viewer, not verified as overlays.
- **62 Agents construct workflows:** an agent edits, runs, benchmarks and
  batches the demonstration through MCP; building a vision workflow from an
  empty document is not shown by an M6 test.
- **74 Desktop integration:** driven on Windows only (WebView2); Linux and
  macOS build the application with and without OpenCV but do not drive it.
  The golden-image comparison is not driven in the desktop; the other M6-H
  tools only as part of the demonstration.
- **76 Documentation:** see below; kept honest increment by increment, the
  row stays partial because several OpenCV families are documented as
  partial.

## OpenCV coverage counts

From the generated `docs/opencv-coverage.md` (OpenCV 4.14.0, `opencv` crate
0.102.0); unique operations by C++ name.

| Module | Functions | Generated | Custom adapter | Awaiting type support | Planned | Excluded | Not assessed |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| core | 220 | 26 | 4 | 5 | 0 | 53 | 132 |
| imgproc | 125 | 21 | 22 | 2 | 3 | 16 | 61 |
| calib3d | 72 | 0 | 0 | 0 | 0 | 4 | 68 |
| video | 14 | 0 | 1 | 0 | 0 | 0 | 13 |
| features2d | 8 | 0 | 0 | 0 | 0 | 0 | 8 |

The table counts free functions: the feature detectors (ORB, SIFT, AKAZE,
BRISK, FAST) and FLANN matchers are classes of features2d and flann,
adapted in `crates/ov-opencv/src/features.rs` and `flann.rs`. Modules
awaiting binding by the `opencv` crate: objdetect, photo, ml, videoio, stitching; not in the build: dnn, gapi.

## Verification

### Locally (Windows 11, Intel Core Ultra 7 356H)

On `79d1de1` (the code of the final head; later commits change only
documentation, CI configuration and the new scenario):

| Check | Result |
| --- | --- |
| `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` | clean |
| `cargo test --workspace` | 749 passed, 0 failed |
| the 12 example suites (`ov test`) | all cases pass (industrial inspection 13 of 13) |
| `pnpm check`, `pnpm test`, `pnpm build` | 0 errors; 296 passed; built |
| `pnpm tauri build --debug`, `pnpm e2e` | all 20 scenarios pass |
| `e2e/inspection.mjs` (new) | 14 checks pass |
| clippy with OpenCV (ov-opencv, ov-cli, ov-mcp; on `3f94f61`), tests with OpenCV (ov-opencv, ov-cli, ov-mcp, ov-session) | clean; 529 passed, 0 failed |
| OpenCV example suites | opencv-edges 4 of 4, industrial-localization 10 of 10 |
| `pnpm tauri build --features opencv`, `pnpm e2e:opencv` | both scenarios pass (7 and 37 checks) |

### CI (GitHub Actions)

Run 48583703156 on `ed9d06d`: all ten jobs green — headless on Linux,
Windows and macOS; OpenCV on Linux, Windows (with the OpenCV desktop
scenarios) and macOS; frontend; desktop on Linux and macOS (build) and
Windows (end-to-end scenarios). Later runs were superseded by newer
pushes; the result on the final head is reported in PR #5.

### Platforms

| | Windows | Linux | macOS |
| --- | --- | --- | --- |
| headless crates, suites | local and CI | CI | CI |
| OpenCV build and tests | local and CI | CI | CI |
| desktop build | local and CI | CI | CI |
| desktop driven (e2e) | local and CI | — | — |
