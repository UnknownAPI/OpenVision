# Industrial inspection (M6 demonstration)

A machined plate with a bored hole, a slot, a glue bead, three screws and a
label carrying a Data Matrix code, inspected by one workflow of the default
build (no OpenCV). It uses the standard library and the **code extension**
(`openvision.codes`, crate `ov-codes`), which is loaded like any other
extension and depends on `ov-core` only.

```sh
cargo run -p ov-cli -- test  examples/industrial-inspection/industrial_inspection.ovtest.json
cargo run -p ov-cli -- batch examples/industrial-inspection/industrial_inspection.ovflow.json \
    examples/industrial-inspection/parts.ovdata.json --input image_path --outcome outcome
cargo run -p ov-cli -- run   examples/industrial-inspection/industrial_inspection.ovflow.json \
    --input image_path=broken_bead.pgm --json --diagnostics off
cargo run --release -p ov-cli --example inspection_bench -- 1920x1200
```

The workflow opens in the desktop application like any other: the match,
the fixture, the circle, the edges, the calipers of the slot and the bead,
the screw regions, the defects and the code are drawn over the image; the
zone mask and the defect mask are raster overlays.

## What it does

| # | Element | Node |
| --- | --- | --- |
| 1 | Load the image and a reference | `std.image.load` (×2) |
| 2 | Prepare a pattern model from the reference (frame `part`) | `std.pattern.train` |
| 3 | Localise the plate (±10°) | `std.pattern.find_shape` |
| 4 | Dynamic fixture from the found pose | `std.fixture.found_in` |
| 5 | Fixture-relative regions (every region below is in frame `part`) | workflow variables |
| 6 | Fit a circle: the bored hole | `std.find.circle` (24 calipers, RANSAC) |
| 7 | Fit two lines: top and bottom edges | `std.find.line` (×2) |
| 8 | Measure a dimension: plate height | `std.geometry.point_line_distance` |
| 9 | Distributed gap: slot width at 9 calipers | `std.inspect.gaps` |
| 10 | Bead along a path: width, offset, missing segments | `std.inspect.bead` |
| 11 | Presence of three screws | `std.inspect.presence` |
| 12 | Mask of the inspected zone | `std.roi.mask` |
| 13 | Classical surface inspection (scratches, spots) | `std.inspect.surface` |
| 14 | Read the label's code (extension node) | `codes.read` |
| 15 | Verify its GS1 check digit (extension expression function) | `codes.gs1_check` |
| 16 | Findings per check and a non-binary outcome | expressions |
| 17 | Vector and raster overlays | outputs (drawn by type) |
| 18 | A reference dataset with expected outcomes | `parts.ovdata.json`, `ov batch` |
| 19 | A test suite with ground truth (13 cases, one invalid) | `industrial_inspection.ovtest.json` |
| 20 | Agent use: edit, run, benchmark, batch through MCP | `an_agent_inspects_edits_and_benchmarks_the_industrial_demonstration` |

## Outcomes

- **bad**: hole or plate height outside ± 0.5 px, a slot sample outside
  17.5–18.5 px, a bead sample outside 6.5–9.5 px or off its path by more
  than 2 px, a missing bead segment, a screw absent, a scratch, or a label
  whose check digit is wrong.
- **unknown**: no plate found, or the label is unreadable (or a screw region
  is not on the image) — nothing definite is wrong, but the part cannot be
  passed.
- **to_clean**: everything is right, the surface has a spot.
- **good**: otherwise.
- **invalid** (not an outcome): the run could not be carried out (a missing
  image).

Without a plate, every measurement is reported as −1 (never a plausible
zero) and the outcome is unknown.

## Images and ground truth

`crates/ov-codes/examples/industrial_inspection_images.rs` renders every
image (640 × 480, 8-bit, 4 × 4 samples per pixel, deterministic noise) and
encodes the Data Matrix with rxing. Plate 400 × 260 (gray 190), hole Ø 44,
slot 18 wide, bead 8 wide along an L-shaped path, screws of radius 11,
label content `4006381333931` (a valid EAN-13).

| Image | Centre | Angle | Change | Expected |
| --- | --- | --- | --- | --- |
| `reference.pgm` | 320, 240 | 0° | — (training) | good |
| `nominal.pgm` | 321.3, 238.6 | 0.4° | — | good |
| `moved.pgm` | 331.5, 228.2 | 3.5° | — | good |
| `contaminated.pgm` | 314.2, 246.1 | −1.8° | a spot (radius 7, gray 140) | to_clean |
| `scratched.pgm` | 326.7, 236.4 | 2.2° | a 2.5 px scratch, 67 px long | bad |
| `missing_screw.pgm` | 317.9, 243.3 | −2.9° | middle screw absent | bad |
| `broken_bead.pgm` | 323.1, 241.7 | 1.1° | 25 px of bead missing | bad |
| `wide_slot.pgm` | 318.4, 237.5 | −0.7° | slot 21 | bad |
| `small_hole.pgm` | 325.6, 244.9 | 2.8° | hole Ø 42 | bad |
| `bad_check_digit.pgm` | 321.9, 239.2 | −1.4° | label `4006381333932` | bad |
| `unreadable_code.pgm` | 316.3, 242.8 | 0.9° | half the code smeared | unknown |
| `empty.pgm` | — | — | no plate | unknown |

Measured (Windows, debug build, 2026-12-10): hole diameters 43.977–44.024
for 44 and 42.003 for 42; plate height 259.990–260.006 for 260; slot means
17.997–18.003 for 18 and 21.002 for 21; bead means 7.994–8.004 for 8; the
found angle within 0.03° of the drawn one. The suite asks for 0.1 px on
the hole and the height and 0.1° on the angle.

These are synthetic images with ideal edges and no lens or lighting
effects: they show that the tools and the logic compute what they should,
not the accuracy or robustness of a camera system.

## Limits seen here

- A bead station at a corner of its path places a straight caliper along
  the other leg and finds no second edge. With 18 samples no station lies
  within 7 px of the corner; with 25, one does and is reported as an
  invalid sample (`missing_second`), not as a width.
- `std.inspect.surface` and `codes.read` work on the whole image even when
  the zone is small: they dominate the run on large images (see the
  benchmark below).
- The pattern model is trained at every run (18 ms of the 640 × 480 run);
  a production line would save the model once (`std.pattern.load`).

## Performance

`crates/ov-cli/examples/inspection_bench.rs` places `nominal.pgm` in the
centre of a larger dark canvas (the part keeps its size, whole-image work
grows), one size per process. Intel Core Ultra 7 356H (16 logical
processors), 31.4 GiB, Windows 11, release build, 2026-12-10; cold = the
first run of a new executor (model training and first file read), warm =
median of 15 runs (5 at 4096 × 3000); diagnostics off; peak working set of
the whole process sampled by PowerShell.

| Stage | 640 × 480 cold / warm | 1920 × 1200 cold / warm | 4096 × 3000 cold / warm |
| --- | ---: | ---: | ---: |
| load (image and reference) | 31.2 / 0.5 ms | 20.3 / 1.7 ms | 26.9 / 7.3 ms |
| localization (train, find, fixture) | 18.2 / 18.1 ms | 45.9 / 45.5 ms | 178.2 / 178.6 ms |
| measurement (circle, lines, slot, bead) | 1.0 / 0.9 ms | 1.0 / 0.9 ms | 1.0 / 0.9 ms |
| presence | < 0.1 ms | < 0.1 ms | < 0.1 ms |
| surface (zone mask and inspection) | 4.9 / 5.1 ms | 34.4 / 35.8 ms | 186.2 / 192.4 ms |
| codes | 3.8 / 3.3 ms | 18.6 / 18.6 ms | 89.1 / 94.5 ms |
| **run** | **59.6 / 28.3 ms** | **120.6 / 102.9 ms** | **482.2 / 474.3 ms** |
| peak working set | 19.9 MiB | 65.8 MiB | 294.1 MiB |

At `full` diagnostics the warm runs are the same within noise (28.1,
102.7, 472.6 ms); the measurement stage takes 1.1 instead of 0.9 ms (the
caliper profiles).
