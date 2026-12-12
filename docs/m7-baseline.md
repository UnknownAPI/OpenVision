# M7 starting baseline: calibration and precision metrology

Prepared on 2026-12-12, after Milestone 6.5 (PR #6, merge `fcc1616`) and
the real-world industrial showcase (PR #7, merge `c5ea3d0`) were merged
into `main`. **This is not the M7 specification.** M7 implementation
waits for the owner's dedicated specification. This document records
three things:

- where M7 starts;
- what it inherits;
- what the earlier milestones leave open for it.

## State of `main` at `c5ea3d0`

Verified on the M6.5 head (tree identical to `fcc1616`), Windows 11 x64
and CI (docs/m6.5-acceptance-review.md, roadmap M6.5 rows 98 and 99):

| Check | Result |
| --- | --- |
| `cargo test --workspace` | 869 passed |
| clippy (workspace, ONNX, OpenCV native) | clean |
| Default suites (CLAUDE.md) | 16, all pass |
| ONNX suites; OpenCV + ONNX | 10; `segment_and_measure` 8/8 |
| ov-opencv native | 324 passed |
| Frontend | `pnpm check` 0 errors, `pnpm test` 320 |
| Desktop end-to-end | `pnpm e2e` 22 scenarios, `e2e:onnx` 103 checks, `e2e:opencv` 7 + 37 checks |
| Pretrained models | `fixtures/pretrained/verify.mjs` 170/170 |
| Showcase cross-check | 35/35 suite cases, 300/300 held-out outcomes, transducer probe 100/100 (on 802e2d0, main merged in) |
| CI | 14 of 14 jobs on `main` at `c5ea3d0`, first attempt (run 48896250797); also on 201b2d8 (M6.5) and bdf35d3 (showcase) |

Known intermittent issues:

- `compare.mjs`, "the primary pane to zoom in". Seen locally and in CI
  run 48892278139; it passed on rerun.
- One `hidpi.mjs` startup timeout (CI run 48874021806).

Neither depends on the change under test.

## Deferrals carried into M7

The owner approved these earlier deferrals with M7 as their destination:

| From | Criterion | What M7 inherits |
| --- | --- | --- |
| M6 | 17 | A Matrix type, separate from images (more pixel formats only when an operation needs them) |
| M6 | 20 | Covariance and reductions; matrix multiply, determinant, inverse, solve, eigenvalues, SVD |
| M6 | 22 | Filters that need the Matrix type (custom kernels larger than 3 × 3, separable filters) |
| M6 | 26 | Remap and polar warps, needed for undistortion |
| M6 | 29 | Blob measurements in physical units directly |

The approved M6.5 deferrals go elsewhere: 67 to M8.5, 92 to M11 and 95
to M8. So do the open showcase items: G3, G4, G5, G7 and G9 to M11, G10
to M8.5 and G13 to M8 (specifications/later-milestones.md).

## What already exists

- **Frames and transforms (M4).** Every geometry value names its frame.
  The available transforms are:
  - rigid, similarity, affine and projective transforms;
  - fixtures and alignment into a part frame (`std.fixture`, the find
    tools);
  - resampling with the pixel-to-frame mapping kept (`std.image.resize`,
    crops).
- **Calibration.** `std.calibration` is a uniform pixel size with an id
  and a version, for one frame. It is used by:
  - `std.image.calibrate`;
  - `std.measure.distance`, `std.measure.area` and
    `std.measure.foreground_area`;
  - the calipers' optional calibration.

  Physical units come only through a valid calibration. There is no lens
  model, no distortion, no calibration estimation, and no uncertainty.
- **Measurement validity.** The find tools reject implausible fits (D4,
  docs/fitting.md):
  - statuses `implausible_center`, `implausible_size`,
    `outside_search_region` and `insufficient_support`;
  - outputs `rejected`, `support` and `valid`.

  A rejected part and an invalid inspection stay distinguishable.
- **Area semantics (ADR 0061, docs/segmentation.md "Area quantities").**
  These are separate quantities, and none replaces another:
  - pixel count;
  - occupied cell area;
  - pixel-centre contour area;
  - pixel-cell boundary area;
  - area mapped into another frame;
  - calibrated physical area.
- **Quantities.** `std.length`, `std.area`, `std.pixel_length` and
  `std.pixel_area` are typed. The expression functions `magnitude` and
  `unit` give a quantity's value and unit (G6).
- **OpenCV (optional).** Contours, fitting, registration and the
  coverage inventory. Calibration functions (`calibrateCamera`,
  `undistort`, `solvePnP`) are not bound yet (docs/opencv-coverage.md).

## Areas that need particular attention in M7

These are the owner's points, with the questions they raise today:

1. **Matrix and numerical operations.** A core Matrix type, distinct from
   images and tensors (M6 17 and 20). It needs:
   - a decision on how it relates to `core.tensor` (ADR 0046);
   - deterministic numerics;
   - documented conditioning and failure codes, for singular matrices and
     non-convergence.
2. **Physical coordinate systems.** World, camera, image and part frames,
   with handedness and units stated. Today's frames are 2D.
3. **Calibration resources.** Versioned and checksummed like model
   resources (ADR 0049). They hold:
   - intrinsics;
   - distortion;
   - extrinsics;
   - the conditions they are valid for.

   Traceability goes back to the target and the images they came from.
4. **Lens distortion.** Undistortion of images (remap, M6 26) and of
   points; the frame of an undistorted image.
5. **Spatial transformations.** Pixel to world through a calibration,
   and the inverse; homographies for planar targets; composing with
   fixtures.
6. **Physical blob measurements (M6 29).** Each of these follows from a
   calibration, without changing the pixel quantities:
   - area, contour area and perimeter;
   - equivalent diameter;
   - oriented bounds.
7. **Geometry area semantics.** A compatible cell-boundary area output
   beside `contour_area` (ADR 0061, open questions). Calibrated areas of
   every kind name their definition.
8. **Measurement validity.** D4's rules carry over to physical results.
   A measurement outside a calibration's valid region is invalid, never a
   silent extrapolation.
9. **Measurement uncertainty.** Propagation from the calibration's
   uncertainty and the sub-pixel fit's residuals into every physical
   result, as a value beside it. It must not be hidden in a tolerance.
10. **Calibration traceability.** Every physical result names:
    - the calibration resource (id, version, checksum);
    - the frame;
    - the conversion path.

## Showcase plan: real calibration and metrology examples

VisA has no calibration, so the showcase claims no millimetre
(examples/real-world-showcase/README.md), and its PCB workflows stay in
pixels. A scale derived from a board's nominal dimensions would be an
assumption, not a calibration.

For M7 the independent showcase adds examples on data that comes with a
calibration:

- a calibration from images of a known target (chessboard, circle grid),
  evaluated by reprojection error on held-out views;
- a part whose dimensions were measured independently, with the
  reference method and its uncertainty stated. It is measured through the
  calibration, with its own uncertainty, and the two are compared;
- a measurement refused outside the calibration's valid region (point 8).

The data is either a public dataset whose licence allows it, or images
captured for the showcase and published with it under a stated licence.
Public data that pairs target views with independently measured parts is
rare. The same rules as the VisA work apply:

- checksums;
- held-out evaluation;
- no tuning on evaluation images.

No dataset is selected or licence-checked yet.

Capturing data is a decision for the owner (hardware, licence). It is
not done silently.
