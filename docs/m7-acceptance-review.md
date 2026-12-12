# Milestone 7 acceptance review

Review of the 100 acceptance criteria of
[specifications/m7-calibration-precision-metrology.md](specifications/m7-calibration-precision-metrology.md)
on branch `claude/m7-baseline` (draft PR #8), 2026-12-12. Status and evidence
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
| Done | 97 | all but the following |
| Partial | 2 | 93, 94 |
| Open until the last push | 1 | 99: CI on the final head |

## Partial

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

## Proposed deferral

**93 and 94, the part that needs an independent physical reference: until such
photographs exist**, at the latest with the first industrial camera set-up
(M12). Consequence: until then no statement about the physical accuracy of a
real set-up may be made, and the documentation says so. This needs the owner's
approval.

## M6 deferrals assigned to M7

| M6 | Result |
| --- | --- |
| 17 | `std.matrix`. Float64 and >4-channel pixel formats stay deferred as approved: no operation needs them |
| 20 | covariance, matrix algebra, decompositions; reductions |
| 22 | kernels from a matrix, Gabor, non-local means, edge-preserving filter. The guided filter stays deferred as approved: its module is not in the build |
| 26 | remap, warps through any mapping, polar |
| 29 | areas, perimeters, centres and directions of regions on the plane |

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

Windows 11, 2026-12-12, on the tree of the last code change; the rows with OpenCV
and ONNX Runtime on `4a119d0`, before the node *Check Marks* was added.

| What | Result |
| --- | --- |
| `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 1007 passed, 0 failed |
| `pnpm check`, `pnpm test`, `pnpm build` | clean; 338 tests in 42 files passed |
| Example suites without native libraries | 23 of 23 passed |
| `ov-opencv` with OpenCV 4.14.0 | 344 tests passed, clippy clean |
| `ov-onnx` with ONNX Runtime; hybrid tests | 18 and 6 passed |
| `ov-mcp` with OpenCV | 47 passed |
| Suites with OpenCV and ONNX Runtime | 22 of 22 passed |

**Desktop.** The owner asked on 2026-12-12 for no more UI tests on the
development machine, so the built application was not driven there on the last
code. CI does it: run 48991719091 on `87bf7f4` passed 14 of 14 jobs with
every desktop scenario, `calibration.mjs` among them. The field *Part height*
of the studio came later; it has a component test and nobody has looked at it
in the built application.

Run 48994572917 on `4a119d0` failed one check of `branches.mjs`: it read the
text of a new node before the canvas had shown it. The scenario now waits for
the same condition; nothing else failed (13 of 14 jobs).
