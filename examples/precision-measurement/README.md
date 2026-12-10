# Precision measurement

A machined plate measured with the M6-G tools in the default build (no
OpenCV): `std.find.rectangle` for the plate, `std.find.circle` for a bored
hole and `std.caliper.find_pair` for a slot. Each dimension is compared with
its nominal value; the tolerance is 0.4 px. Everything is in pixels (no
calibration).

```sh
cargo run -p ov-cli -- test examples/precision-measurement/precision_measurement.ovtest.json
cargo run -p ov-cli -- run examples/precision-measurement/precision_measurement.ovflow.json --input image_path=burr.pgm --json
```

The workflow opens in the desktop application like any other; the plate,
the hole, the slot's edges and the calipers Find Rectangle placed are drawn
over the image.

## Images and ground truth

`generate.mjs` renders every image (400 × 300, 8-bit) by integrating the
scene over 8 × 8 samples per pixel: a plate (gray 200) on a dark, slightly
textured background, with a hole and a slot (gray 40). The values below are
what it draws; the workflow never sees them.

| Image | Centre | Angle | Plate | Hole Ø | Slot | Outcome |
| --- | --- | --- | --- | --- | --- | --- |
| `nominal.pgm` | 200, 150 | 0° | 220 × 140 | 40 | 16 | good |
| `moved.pgm` | 203.4, 147.2 | 1.3° | 220 × 140 | 40 | 16 | good |
| `wide_slot.pgm` | 198.6, 151.5 | −0.8° | 220 × 140 | 40 | **17** | out_of_tolerance |
| `small_hole.pgm` | 201.2, 149.3 | 0.6° | 220 × 140 | **39** | 16 | out_of_tolerance |
| `long_plate.pgm` | 200.5, 150.5 | 0° | **221.2** × 140 | 40 | 16 | out_of_tolerance |
| `burr.pgm` | 199.3, 150.8 | −1.1° | 220 × 140, a 20 × 5 px burr on one edge | 40 | 16 | good |
| `noisy.pgm` | 201.7, 148.6 | 0.9° | 220 × 140, noise σ 4 | 40 | 16 | good |
| `empty.pgm` | — | — | no plate | — | — | not_found |

The test suite asks for 0.1 px on positions and dimensions and 0.05° on
the angle (twice that with noise). Measured on Windows (debug build,
2026-12-10): plate dimensions within 0.02 px, the plate's centre within
0.01 px, slot widths within 0.006 px, hole diameters within 0.01 px
(39.991–40.002 px for 40, 39.004 for 39). Before the calipers of Find
Circle followed the expected outline they measured the holes 0.04–0.07 px
small: docs/fitting.md, "Diameter bias". The burr moves one caliper's edge 5 px; RANSAC rejects it
(`plate_outliers` 1) and the plate's height stays within 0.01 px.

These are synthetic images with straight, ideal edges and no lens or
lighting effects: they show what the tools compute, not the accuracy of a
camera system.

## Outcomes

- `good`: every dimension within the tolerance of its nominal value.
- `out_of_tolerance`: one or more outside.
- `incomplete`: the plate was found, the hole or the slot was not.
- `not_found`: no plate (Find Rectangle needs all four sides): no
  dimension is reported (−1), never a measurement of zero.
