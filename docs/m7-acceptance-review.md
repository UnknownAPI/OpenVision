# Milestone 7 acceptance review

Review of the 100 acceptance criteria of
[specifications/m7-calibration-precision-metrology.md](specifications/m7-calibration-precision-metrology.md)
on branch `claude/m7-baseline` (PR #8), 2026-12-12; accepted by the owner and
merged into `main` the same day (`af8accd`). Status and evidence
of every criterion are in the Milestone 7 table of [roadmap.md](roadmap.md),
the source of truth.

## What the results mean

Four things are easily taken for one another. They are kept apart here.

| | Evidence | What it says |
| --- | --- | --- |
| Numerical accuracy | exact data, simulated pictures, OpenCV as second implementation | the computation is right |
| Reprojection on real photographs | thirteen photographs of OpenCV's samples: 0.172 px, 0.177 px on three kept apart | the methods work with a real lens |
| Independent physical accuracy | **none** | no part with a measured size was available |
| Measurement uncertainty | stated by the user and propagated; checked against random repetition | as good as what is stated |

**This is not a release for production metrology.** It would need a part or
gauge with a known uncertainty, measured on the actual set-up over its whole
field and over time.

## Summary

| Status | Count | Criteria |
| --- | ---: | --- |
| Done | 98 | all but the following |
| Deferred with approval | 2 | 93, 94 |

99: CI run 49002954967 on `93b3e73`, the merged head: 14 of 14 jobs pass. Two macOS jobs never got a runner in the first attempt and passed in the second; no code changed between them.

## Deferred with the owner's approval

**93 — A real calibration-target example, independently validated.** Done:
real photographs, three of them kept apart from the estimation, and the same
estimate as OpenCV. Missing: a dimension that does not come from the target
itself. The 25 mm of the squares have no recorded uncertainty.

**94 — Physical precision inspection with disclosed reference evidence.** Done:
the whole inspection with uncertainty and decisions (demonstration D), against
the exact truth of simulated pictures, and disclosed as that. Missing: a real
part with a reference measurement.

Both miss the same thing: a target and a part whose dimensions were measured
independently, photographed with one camera. Nothing in the software waits for
it. It takes:

1. a printed or bought target, with at least two of its distances measured
   with a caliper or better, and that instrument's uncertainty;
2. a flat part with holes or edges measured the same way;
3. about fifteen photographs of the target, five with target and part in one
   plane, focus and zoom fixed.

**Approved on 2026-12-12**: the physical experiments of 93 and 94 are deferred
and due no later than M12, earlier if equipment and reference measurements
become available. The deferral concerns the physical evidence, not the
software. Until then no statement about the physical accuracy of a real set-up
may be made. How it will be shown:
[physical-validation-protocol.md](physical-validation-protocol.md).

## M6 deferrals assigned to M7

| M6 | Result |
| --- | --- |
| 17 | `std.matrix`. Float64 and >4-channel pixel formats stay deferred as approved: no operation needs them |
| 20 | covariance, matrix algebra, decompositions; reductions |
| 22 | kernels from a matrix, Gabor, non-local means, edge-preserving filter. The guided filter stays deferred as approved: its module is not in the build |
| 26 | remap, warps through any mapping, polar |
| 29 | areas, perimeters, centres and directions of regions on the plane |

## All approved deferrals so far

What M7 closed and what stays open, so that nothing is lost.

| From | What | State after M7 | Due |
| --- | --- | --- | --- |
| M6 13 | adapters for OpenCV algorithms with state across runs | **closed in M9** | — |
| M6 17 | matrix type | **closed in M7** | — |
| M6 17 | Float64, signed 16-bit, more than four channels | open | when an operation needs them |
| M6 20 | covariance, reductions, matrix algebra | **closed in M7** | — |
| M6 21 | Bayer demosaicing | open | M12 |
| M6 22 | large and separable kernels, Gabor, non-local means | **closed in M7** | — |
| M6 22 | guided filter | open | when its contrib module is built |
| M6 25 | non-maximum suppression as a node | **closed in M9** | — |
| M6 26 | remap, polar | **closed in M7** | — |
| M6 27 | seeded region growing, colour segmentation as a node | **closed in M9** | — |
| M6 29 | blobs in physical units | **closed in M7** | — |
| M6 31, 33 | desktop scenarios for features and for registered images | open | M6 follow-up |
| M6 32 | feature matches across two views | open | M6 follow-up |
| M6 74 | driving the desktop on Linux and macOS | open | when a WebDriver path exists |
| M6.5 67 | trained industrial anomaly families | open | M8.5 |
| M6.5 92 | independent inference extension, loaded dynamically | open | M11 |
| M6.5 95 | validation of anomaly inspection on industrial data | open | M8 |
| M7 93, 94 | independent physical reference | open | M12 at the latest |

The six areas of ADR 0061 stay distinct (docs/segmentation.md, "Area
quantities"): pixel count, occupied cells, contour, mapped frame, calibrated.

## Independent verification

The showcase session was told on 2026-12-12 what exists and asked to check it.
It has not answered: **no independent check of M7 took place.**

## Known limits

- One camera, flat targets, measurements in a calibrated plane. A part above
  or below it is measured wrong unless its height is stated, and nothing
  notices.
- A moved camera or a changed focus is only noticed with marks fixed to the
  plane (`calib.calibration.check_marks`), or by validating again.
- The telecentric model is a scale.
- Detected corners carry a systematic error of about 0.014 px on simulated
  pictures without noise.
- Linear propagation is only right for small uncertainties; near an angle of 0
  it is wrong, and Monte Carlo is right.
- The model of demonstration E is constructed. It shows the interplay, not how
  well a network segments.

## Licences

The photographs of `examples/calibration/opencv-left` and the marker
dictionaries come from OpenCV (Apache-2.0); attribution is beside them. All
other pictures are simulated by this project.

## Verification

Windows 11, 2026-12-12, on the tree of the last code change
(`7d1da79`; after it only tests, CI and documents changed).

| What | Result |
| --- | --- |
| `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 1007 passed, 0 failed |
| `pnpm check`, `pnpm test`, `pnpm build` | clean; 339 tests in 43 files passed |
| Example suites without native libraries | 23 of 23 passed |
| `ov-opencv` with OpenCV 4.14.0 | 344 tests passed, clippy clean |
| `ov-onnx` with ONNX Runtime; hybrid tests | 18 and 6 passed |
| `ov-mcp` with OpenCV | 47 passed |
| Suites with OpenCV and ONNX Runtime | 22 of 22 passed |

**Desktop.** The owner asked on 2026-12-12 for no more UI tests on the
development machine, so the built application was not driven there on the last
code. CI does it.

**Correction (2026-12-12).** This review said that CI had run `calibration.mjs`.
It had not: `calibration.mjs` and `inference.mjs` were in `pnpm e2e` but not in
`ci.yml`. Until then the studio had only been driven locally, on an earlier
commit of the same day (17 checks). Both now run in CI, and
`src/test/e2e-in-ci.test.ts` fails when a scenario of `pnpm e2e` is missing
there. `calibration.mjs` also covers the part height: refused without its
uncertainty, saved, and the part measured through the saved file.

Run 48994572917 on `4a119d0` failed one check of `branches.mjs`: it read the
text of a new node before the canvas had shown it. The scenario now waits for
the same condition; nothing else failed (13 of 14 jobs).
