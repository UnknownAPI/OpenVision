# Calipers

Milestone 6-G. `std.caliper.find_edges` and `std.caliper.find_pair`
(`crates/ov-std/src/caliper.rs`, every build).

## What a caliper does

A caliper is a `std.rotated_rectangle`: its **width** is the search length
along its angle, its **height** the projection width across it. Given in
the image's frame, or in a fixture's frame with the `fixture` input (the
caliper then follows the part; without the fixture it fails with
`frame-mismatch`).

1. **Sampling.** On a grid of the rectangle, Sample Step (0.5 px) along
   and Projection Step (1 px) across, bilinear between pixel centres.
   Samples outside the image are left out (Border `clip`, counted in the
   profile's `outside`) or refused (`require_inside`: `roi-outside-image`).
   Bounded: at most 100 000 positions and 4 000 000 samples
   (`too-many-samples`).
2. **Projection.** The mean across the rectangle at each position.
3. **Smoothing.** A Gaussian along the profile, σ = Smoothing (1 px; 0
   for none), renormalised where samples are missing.
4. **Gradient.** Central differences, in gray levels per pixel; positive is
   dark to light in the search direction.
5. **Candidates.** Local extrema of the gradient of at least Minimum
   Contrast (10), either sign. A plateau counts once.
6. **Subpixel.** `centroid` (default): the centroid of the gradient over
   the extremum's lobe (samples of the same sign, falling away from it,
   above a tenth of it). `parabola`: a parabola through the extremum and
   its neighbours. `gaussian`: the same through their logarithms.
7. **Transition** (`dark_to_light`, `light_to_dark`, `either`) filters the
   candidates; **Selection** reports `first`, `last`, `strongest`,
   `closest` (to Expected Distance from the start) or `all` (in order, at
   most Maximum Edges).

Outputs: the selected edge(s) (`std.caliper_edge`: position in the image's
frame, distance from the start, signed contrast, transition, direction),
Found, Count, every candidate, the **profile** (`std.caliper_profile`:
start, end, length, step, half width, the centre-line samples, the
projected, smoothed and gradient values, samples outside the image, the
minimum contrast, the expected distance, every candidate and what the
caliper did with it: `selected`, `not_selected`, `wrong_transition`,
`unpaired`) and a **status**:
`found`, `no_edge` (nothing reaches the contrast) or `wrong_transition`
(edges exist, none of the asked transition). A failed run (bad input, a
caliper outside the image with Require Inside) is an invalid result, not a
status. Overlays: an edge is a tick across the caliper, a profile the
search line with an arrow, a pair both ticks and the span.

## Profile plots

A profile has a diagnostic plot (ADR 0043): the projected, smoothed and
(on a right axis) gradient values against the distance along the caliper,
the centre line hidden until asked for, the minimum contrast as ±levels,
every candidate as a marker — accepted (▲) or rejected (✕, with the
reason) — and the expected distance (◇). The plot lies along the caliper
in the image: in the desktop the selected candidate and the cursor are
highlighted there. The find tools output the profile of each caliper
(`profiles`, an absent one where a caliper fell outside the image), one
plot per caliper; the inspector chooses which. `ov` users read the
values from the profile; agents use MCP `plot_output`.

## Edge pairs

`std.caliper.find_pair` pairs an edge of the First transition with a later
edge of the Second (a bright bar: dark→light then light→dark; a gap or
slot: the reverse), keeps pairs whose width lies from Minimum to Maximum
Width, and reports one by Selection: `strongest` (its weaker edge
strongest), `closest` (to Nominal Width), `first`, `last`, `widest`,
`narrowest`. Width is a `std.pixel_length` in the image's frame; Length a
`std.length` when a calibration of that frame is given. When no pair
qualifies both are absent — never a zero width — and Status says why:
`missing_first`, `missing_second`, `no_pair_in_range` or `no_edge`.

## Subpixel accuracy

`crates/ov-std/examples/caliper_eval.rs` renders a straight edge by
integrating the ideal step (sharp, or blurred by a Gaussian) over each
pixel with 32 × 32 samples, rounds to 8 bits, and measures it with the
default caliper (30 × 10 px, σ 1, step 0.5) at 64 positions spread over
one pixel, the caliper's samples deliberately not symmetric to the edge.
Error is along the edge normal. Repeatability is the standard deviation
over 30 noise draws at one position. Windows 11, release, 2026-12-10;
synthetic images — what the method can do, not what a camera will.

Centroid (default):

| Edge | Method | Found | Bias (px) | MAE (px) | RMS (px) | Worst (px) | Repeatability σ (px) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| sharp step, 170 levels | centroid | 64/64 | -0.0071 | 0.0116 | 0.0142 | 0.0315 | — (no noise) |
| blurred σ 1 px | centroid | 64/64 | +0.0009 | 0.0025 | 0.0030 | 0.0071 | — (no noise) |
| blurred σ 2.5 px | centroid | 64/64 | +0.0014 | 0.0083 | 0.0106 | 0.0218 | — (no noise) |
| low contrast, 20 levels | centroid | 64/64 | -0.0101 | 0.0174 | 0.0213 | 0.0487 | — (no noise) |
| edge at 23° | centroid | 64/64 | +0.0025 | 0.0026 | 0.0034 | 0.0065 | — (no noise) |
| edge at 45° | centroid | 64/64 | -0.0070 | 0.0076 | 0.0094 | 0.0180 | — (no noise) |
| noise σ 2 | centroid | 64/64 | +0.0015 | 0.0067 | 0.0083 | 0.0190 | 0.0088 (30 of 30) |
| noise σ 8 | centroid | 64/64 | +0.0038 | 0.0275 | 0.0332 | 0.0785 | 0.0357 (30 of 30) |
| noise σ 8, 20 levels | centroid | 64/64 | +0.0012 | 0.2402 | 0.2918 | 0.6263 | 0.4002 (30 of 30) |

The parabola and Gaussian locators are less accurate on every edge here
(RMS 0.031–0.032 px against 0.014 on the sharp step, 0.041 against 0.033 at
noise σ 8); the run prints all three. Unit tests assert 0.025 px on sharp
steps at five positions, 0.05 px on turned edges and fixture-relative
calipers, 0.06 px on pair widths.

Findings and limits:
- Bias stays within ±0.01 px; the error is a periodic "pixel locking" of
  bilinear sampling, largest on sharp edges (worst 0.03 px) and smallest on
  slightly blurred ones (0.007 px at σ 1).
- Noise dominates at low contrast: with 20 levels of contrast and noise σ 8
  the worst error is 0.63 px and the repeatability 0.40 px — larger
  projection widths or smoothing help; the strongest candidate can then
  be a noise peak.
- Edges of curved outlines, corners inside the caliper and neighbouring
  edges closer than about 3σ bias the position; not evaluated here.

## Not yet

- The caliper's profile is a value (inspector, `ov run --json`, MCP) and
  drawn as its search line, but not plotted in the viewer's profile chart.
- Uncertainty of a measured position (M7).
