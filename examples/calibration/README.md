# Calibration and physical measurement

Eight workflows, from a mapping known on paper to a part judged in
millimetres. Each has a test suite.

```sh
cargo run -p ov-cli -- test examples/calibration/planar.ovtest.json
```

**What they prove.** Every picture but those of `opencv-left/` is simulated.
Simulated pictures show that the computation is right: their truth is exact.
They say nothing about the accuracy of a real camera, lens, light or part.
The photographs show that the methods work on real optics; their only length,
a square of 25 mm, has no recorded uncertainty, so nothing here is a
traceable measurement.

| | Workflow | Shows | Truth |
| --- | --- | --- | --- |
| A | `planar` | the five planar models, an outlier, a model too simple, a plane that cannot be mapped | the mapping in the input |
| B | `camera` | focal lengths, principal point and distortion from ten pictures, judged with three others | the camera written in the workflow |
| C | `real_camera` | the same from thirteen photographs; a row of corners becomes straight | none; photographs kept apart, and straightness |
| D | `part_inspection` | a part found by pattern, its holes, slot and width in millimetres with uncertainty | `bench.truth.json` |
| E | `defect_area` | a model marks a stain, calipers refine it, the limit is in mm² (needs `--features onnx`) | `bench.truth.json` |
| F | `refusal` | nine reasons not to measure, and how each is told apart from a bad part | — |
| G | `decisions` | four decision rules near and far from the limits | on paper: u = 0.05 · s · √2 mm |
| H | `thick_part` | a part 8 mm thick, measured on its top with the plane of the table below it; roundness, place, parallelism | `truth.json` of `--scene thick` |

## What was measured

Windows 11, debug build, 2026-12-12.

| | Result | Truth |
| --- | --- | --- |
| A: distance, area, matrix | 50 mm, 600 mm², to 10⁻¹² | 50 mm, 600 mm² |
| B: focal lengths | 719.96, 723.55 px | 720, 723.6 px |
| B: principal point | (328.18, 235.32) px | (328, 235.2) px |
| B: residual, pictures used / kept apart | 0.0155 / 0.0158 px | noise of 0.5 % |
| B: a point projected at a given pose | 0.23 px off | the lens formula |
| C: residual, photographs used / kept apart | 0.172 / 0.177 px | — |
| C: RMS of a row from a line, before / after | 0.63 / 0.09 px | 0 px |
| D: holes | 9.998 and 5.996 mm, u = 0.005 mm | 10 and 6 mm |
| D: pitch, width, slot | 34.928, 56.000, 4.000 mm | 34.928, 56, 4 mm |
| E: stain, on the grid of the model | 19.9 mm², u = 3.0 mm² | 19.63 mm² |
| E: stain, refined boundary | 19.59 mm² | 19.63 mm² |
| H: hole, width, off its place | 9.996, 36.005, 0.001 mm | 10, 36, 0 mm |
| H: hole, width measured on the plane of the table | 10.590, 38.098 mm | 10, 36 mm |
| H: roundness of the hole / what noise alone gives | 0.0106 / 0.0100 mm | 0 |

In B the residual is fifteen times smaller than the error of a projection at
a pose that was given. Both are right: a small error of the principal point
moves every fitted pose a little and leaves no residual. A small residual is
therefore not the accuracy of the camera.

OpenCV's own `left_intrinsics.yml` for the photographs of C has f = 535.9 px
with a mean residual of 0.39 px, and one photograph at 1.18 px. The
estimation here gives f = 533.2 px at 0.17 px from photographs that include
that one.

## Files

| File | What it is |
| --- | --- |
| `board.ovtarget.json`, `plane.png`, `plane_check.png`, `part_*.png`, `bench.truth.json` | written by `ov calibration simulate --to <folder>`; `bench.truth.json` is its `truth.json` |
| `bench.ovobservations.json`, `bench.ovcalib.json` | found and computed from them (below) |
| `bench_altered.ovcalib.json` | one number changed by hand: its checksum no longer fits |
| `bench_singular.ovcalib.json` | a matrix without an inverse |
| `bench_invalidated.ovcalib.json` | `ov calibration status … invalidated` |
| `thick_part.png`, `table.ovcalib.json` | the picture of `ov calibration simulate --scene thick`; the plane of its `table.png`, fitted with the camera of its `view_*.png` |
| `camera_only.ovcalib.json` | the camera of C: no measurement plane |

```sh
ov calibration detect bench.ovobservations.json plane.png --check plane_check.png --target board.ovtarget.json
ov calibration edit bench.ovobservations.json '{"type":"set_validator","method":{"node":"calib.calibration.validate","inputs":{"placement":"moved"}}}'
ov calibration fit bench.ovobservations.json --to bench.ovcalib.json
```

The second line says that the board was moved on the plane before
`plane_check.png` was taken. Without it the calibration is refused, with the
reason.

`decisions` shows rules; it does not recommend one. Who bears the risk of a
wrong decision decides which rule is right.
