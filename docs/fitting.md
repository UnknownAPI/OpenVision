# Geometric fitting

Milestone 6-G. `std.fit.line`, `std.fit.circle` and `std.fit.ellipse`
(`crates/ov-std/src/fitting.rs`, every build). The older
`std.geometry.fit_line` and `std.geometry.fit_circle` (plain least squares,
no outlier handling) stay for existing workflows.

## Inputs and outputs

- **Points:** a `List<std.point2d>`, all in one frame (`frame-mismatch`
  otherwise), at most 1 000 000 (`too-many-points`). Optional **weights**,
  one non-negative number per point (`weights-mismatch`); weight 0 leaves
  a point out of the fit but it still gets a residual.
- **Method** (`std.fit_method`):
  - `least_squares`: every point by its weight. Lines by total least
    squares (perpendicular distances). Circles algebraically (Kåsa) on
    centred, scaled coordinates, then refined on the geometric distances
    (Gauss–Newton). Ellipses by the direct fit of Halíř and Flusser
    (algebraic distance; always an ellipse when one exists).
  - `ransac` (default): random minimal samples (2, 3 or 5 points) from a
    seeded generator (SplitMix64: the same Seed gives the same fit on every
    platform), at most Maximum Iterations; the model with most points
    within Inlier Distance wins (fewest squared residuals on ties); it is
    then refitted by least squares on its inliers, up to three times.
    Cancellation is checked every 64 samples.
  - `huber`: least squares, then reweighted (weight 1 within Inlier
    Distance, Inlier Distance / |residual| beyond), 30 times or until a
    reweighted fit fails.
- **Outputs:** the geometry (absent unless the fit is valid), Valid,
  **Status** (`fitted`, `too_few_points`, `degenerate`,
  `too_few_inliers`), the inliers and outliers as point lists (drawn over
  the image), the signed **residual** of every input point, the inlier
  count, and RMS and maximum residual of the inliers.

Residuals are geometric distances: from a line, positive left of its
direction; from a circle and an ellipse, positive outside. The distance to
an ellipse is computed exactly (Eberly's bisection; checked against dense
sampling in the tests).

## When there is no fit

The geometry is absent — never a guess — when:
- there are fewer points than the shape needs (2, 3, 5) or than Minimum
  Inliers: `too_few_points`;
- the points do not determine it: coincident points, collinear points for
  a circle, points that no ellipse passes through: `degenerate`;
- fewer than Minimum Inliers lie within Inlier Distance:
  `too_few_inliers`.

## Tests

`fitting.rs`: a line with three gross outliers (RANSAC finds the true
angle within 0.2° and the three outliers; plain least squares is pulled
off), a circle from a 90° arc (0.1 px), an exact ellipse (1e-6 px and
1e-4°), geometric residuals of an ellipse, every failure status, seeded
determinism, Huber against a single outlier, and the node outputs.

## Find tools

`std.find.line`, `std.find.circle`, `std.find.ellipse` and
`std.find.rectangle` (`crates/ov-std/src/find.rs`) place calipers
(docs/calipers.md) along an expected shape, take one edge from each
(Transition, Selection — first, last, strongest, or closest to the expected
outline; not `all` — and Minimum Contrast), and fit the edges with the
methods above. The expected shape is in the image's frame or a fixture's
(the tool then follows the part); results are in the image's frame.

- **Line:** the Expected rotated rectangle's width is the line's extent,
  its height the search length; Calipers (10) are spread along it and
  search towards its +y side (Outward) or the other way (Inward). The
  fitted line points the region's way.
- **Circle:** radial calipers centred on the Expected circle, Search
  Length (20) long, over Sweep degrees from Start Angle (an arc), outward
  or inward.
- **Ellipse:** the same on rays from the Expected ellipse's centre (each
  caliper centred where its ray meets the ellipse; radial, not normal to
  it).
- **Rectangle:** Calipers per side on the Expected rectangle's four sides
  (below, right, above, left in its frame), a robust line per side; the
  rectangle's angle is the mean of the four directions (on doubled
  angles), its centre, width and height from the distances between
  opposite lines; the corners are where neighbouring side lines meet. No
  rectangle unless every side fits; **Side Status** says which did not.

Caliper Width 0 shares the outline among the calipers; on curved shapes
it is also at most `sqrt(0.24 ρ)` (ρ: the circle's radius, the ellipse's
smallest radius of curvature b² / a), which keeps a caliper local when
the outline differs from the one expected. The calipers of Find Circle
and Find Ellipse follow the expected outline (below), so wider calipers,
set explicitly, average more noise without moving the edge.

### Plausibility: a fit is not yet the feature (D4)

A fit says how well a shape passes through the edges found; it does not
say that the shape is the feature the region describes. Nearly collinear
edges on a small arc, an edge of the wrong structure or a straight edge
crossing the ring fit a huge circle very well, with its centre far away
(the showcase measured a transducer spacing of 11 991 px instead of about
560 on one good board this way). The find tools (not the generic
`std.fit.*`) therefore check each fit against the expected geometry,
in the image's frame (a fixture's pose applied):

| Tool | Check | Input (none: automatic) | Status |
| --- | --- | --- | --- |
| Find Circle, Find Ellipse | centre distance from the expected centre | Maximum Centre Offset (the search length) | `implausible_center` |
| Find Circle, Find Ellipse | radius, each semi-axis, against the expected | Maximum Size Deviation (half the search length) | `implausible_size` |
| Find Line, each side of Find Rectangle | distance from the expected line at the outer calipers | Maximum Offset (half the search band) | `outside_search_region` |
| Find Line, Circle, Ellipse | inlier edges ÷ calipers | Minimum Support (0: off) | `insufficient_support` |

The automatic limits follow from the search: the edges lie within half
the search length of the expected outline, so a radius differing by more
is not that outline; a centre may move further (a part off its nominal
position, a partial arc). On the showcase's PCB boards the first choice,
half the search length for the centre too, rejected the reference
board's correctly found transducer (centre 20 to 40 px from nominal);
the size check alone rejects the false circles.

An implausible fit is not valid: the geometry is absent, Valid is false
and Status says why. The fit itself is the `rejected` output, for
diagnosis only, and `support` is reported for every fit. A small
residual alone is never taken as validity.

Verified (`find.rs` tests): a straight edge through the ring is not a
circle; a disc 5 px off centre is found within the automatic limits and
rejected by explicit ones; a quarter arc is plausible, and below Minimum
Support it is `insufficient_support`; a line 30° off its band is
`outside_search_region`; a rectangle side cut on a slant fails alone in
Side Status. The precision-measurement and industrial suites are
unchanged. On the showcase's 100 PCB evaluation samples, 4 changed: three
spacings of 10 200–11 991 px (one good board, two anomalies) and one
anomaly at 568 px no longer have a circle; the other 96 are identical.

### Diameter bias

The first precision example measured its 40 px hole 0.04–0.07 px small
on every image. `crates/ov-std/examples/circle_bias.rs` renders disks
by integrating the ideal outline over each pixel (32 × 32 samples, 8-bit)
at 16 fractional centres per configuration and splits the error into the
caliper stage (mean distance of the edge points from the true centre,
minus the radius) and the fit stage (fitted radius minus that mean).

Findings with straight calipers (Windows, release build, 2026-12-10):

- the fit contributed nothing (`fit − points` 0.0000 on full circles,
  RANSAC and least squares alike); the whole bias was in the calipers;
- it did not depend on polarity, contrast, smoothing, sample step or the
  subpixel method; it grew with the caliper width (radius 20: −0.029 px in
  diameter at width 1, −0.048 at the default 2.19, −0.111 at 4, −0.346 at
  8) and with 1 / r (−0.057 at r 5 with width 0.98);
- two mechanisms, both geometric: (1) a straight band across an arc of
  radius ρ sees the outline at lateral offset s moved s² / (2ρ) inward,
  and the band's samples include both of its edges, so the mean of s² is
  larger than the w² / 12 the earlier width rule assumed (−0.02 px in
  radius at the default width, not −0.01); (2) every sample itself sees a
  spread across of 1/4 px² — the pixel's area (1/12) and the bilinear
  interpolation tent (1/6) — which moves the edge 1 / (8ρ) inward even on
  a single line (−0.0076 px at r 20, −0.028 at r 5, matching the residual
  at one sample across).

The fix, general to any curved outline: Find Circle and Find Ellipse
bend each caliper's samples to follow the expected outline. The bend is
measured on the expected circle or ellipse itself (where lines at ±half
the width cross it, `outline_bend`), so it holds for ellipses crossed
obliquely and for both search directions; a sample at `s` across is
read `bend · (s² + 1/4)` further along, and the edge point is reported
on the caliper's centre line. Nothing is calibrated on the result: no
offset, no dependence on the measured radius. Straight calipers (Find
Line, Find Rectangle, `std.caliper.*`) are unchanged.

After the fix (diameter error, mean and spread over 16 centres; the
table is the harness's output):

| Configuration | points − r | fit − points | diameter error | spread | found |
| --- | --- | --- | --- | --- | --- |
| baseline: dark hole r 20, sharp, defaults | +0.0019 | -0.0000 | +0.0038 | 0.0028 | 16/16 |
| r 5 | -0.0028 | -0.0010 | -0.0075 | 0.0056 | 16/16 |
| r 10 | -0.0021 | -0.0000 | -0.0043 | 0.0058 | 16/16 |
| r 40 | -0.0004 | -0.0000 | -0.0008 | 0.0052 | 16/16 |
| r 80 | +0.0014 | +0.0000 | +0.0028 | 0.0019 | 16/16 |
| bright disk on dark | +0.0022 | -0.0000 | +0.0044 | 0.0028 | 16/16 |
| low contrast (20 levels) | +0.0021 | -0.0000 | +0.0042 | 0.0039 | 16/16 |
| blur σ 1 | +0.0006 | -0.0000 | +0.0013 | 0.0009 | 16/16 |
| blur σ 2 | -0.0001 | -0.0000 | -0.0003 | 0.0017 | 16/16 |
| noise σ 4 | +0.0028 | -0.0000 | +0.0055 | 0.0100 | 16/16 |
| expected radius +0.7 | -0.0031 | +0.0000 | -0.0061 | 0.0016 | 16/16 |
| expected radius −0.7 | -0.0002 | -0.0000 | -0.0005 | 0.0018 | 16/16 |
| caliper width 1 | -0.0018 | -0.0001 | -0.0038 | 0.0021 | 16/16 |
| caliper width 4 | +0.0008 | +0.0000 | +0.0015 | 0.0025 | 16/16 |
| caliper width 8 | +0.0013 | -0.0000 | +0.0027 | 0.0025 | 16/16 |
| sample step 0.25 | -0.0000 | -0.0000 | -0.0001 | 0.0020 | 16/16 |
| sample step 1 | +0.0023 | -0.0000 | +0.0047 | 0.0036 | 16/16 |
| smoothing 0 | +0.0038 | -0.0001 | +0.0075 | 0.0070 | 16/16 |
| smoothing 2 | +0.0020 | -0.0000 | +0.0040 | 0.0019 | 16/16 |
| subpixel parabola | +0.0016 | -0.0001 | +0.0030 | 0.0061 | 16/16 |
| subpixel gaussian | +0.0015 | -0.0001 | +0.0029 | 0.0059 | 16/16 |
| 8 calipers | +0.0006 | -0.0001 | +0.0011 | 0.0057 | 16/16 |
| 128 calipers | -0.0013 | +0.0000 | -0.0027 | 0.0017 | 16/16 |
| half arc (180°) | +0.0024 | +0.0016 | +0.0080 | 0.0132 | 16/16 |
| quarter arc (90°) | -0.0013 | +0.0148 | +0.0268 | 0.0390 | 16/16 |
| least squares fit | +0.0019 | -0.0000 | +0.0038 | 0.0028 | 16/16 |

Remaining limits: on partial arcs the fit stage dominates (a 90° arc:
+0.027 ± 0.039 px) because radius and centre trade off along a short
arc; optical blur of a real disk moves its 50 % contour inward by about
σ² / (2r), which the renderer here (erf of the radial distance) does not
model and the method does not correct, since it cannot know the optics.
Regression test: `wide_calipers_on_a_small_hole_measure_its_diameter`
(radius 12, default and 6 px wide calipers, within 0.03 px; 0.077 px
small at the default width with straight calipers). Synthetic images:
this is what the method computes, not the accuracy of a camera system.

Every find tool also outputs the edge points, how many calipers found an
edge and the calipers placed (as rotated rectangles in the image's frame,
drawn over the image), so a failed find shows where it looked.

Tests (`find.rs`, integrated synthetic images, no noise): a line with a
5 px notch under one caliper (the notch is an outlier, the line within
0.05 px and 0.2°); a circle (centre and radius within 0.05 px); a rotated
ellipse (axes within 0.1 px, angle within 0.3°); a rotated rectangle
(centre 0.05 px, sizes 0.1 px, angle 0.1°); a blank image and a missing
side (no geometry, statuses). No evaluation on real images yet.

Failure and frame cases (`find.rs`, `caliper.rs`, M6-G verification):

| Case | Behaviour | Test |
| --- | --- | --- |
| Region in a fixture's frame, fixture given | found where the part puts it (within 0.03 px), result in the image's frame | `a_find_tool_follows_a_fixture_and_refuses_a_foreign_frame` |
| Region in a frame the image is not in | run fails, `frame-mismatch` | same |
| Image whose pixels are 0.5 frame units | geometry in frame units (radius halved) | `results_are_in_the_image_frame_and_shear_is_refused` |
| Sheared pixel mapping | run fails, `pixel-mapping-unsupported` | same |
| Wrong polarity | no circle, `valid` false, `too_few_points`, `found_count` 0, no RMS | `the_wrong_polarity_finds_nothing_and_says_so` |
| Concentric edges | `first`/`last` pick the inner/outer one | `selection_chooses_among_concentric_edges` |
| Two calipers for a circle | no circle, `too_few_points` | `insufficient_or_degenerate_edge_points_give_no_circle` |
| Collinear points | `degenerate`, no geometry | `fitting::tests::too_few_degenerate_or_unsupported_points_give_no_geometry` |
| Hole half outside the image | found from the visible arc; outside calipers have no profile | `a_partly_visible_circle_is_found_from_its_visible_arc` |
| Noisy image with a notch, run twice | identical outputs | `find_tools_are_deterministic` |
| Edge pair with a calibration of another frame | run fails, `calibration-mismatch` | `a_calibrated_pair_gives_a_length` |
| Edge pair without calibration | width in pixels, no length | same |

Validity and measurement are separate outputs: `valid` and `status`
say whether there is a fit; the geometry and RMS are absent, never 0,
when there is none.

**Limitation.** A find tool does not compare what it found with the
expected shape. Calipers of a circle that all cross one straight edge
give points that are collinear up to sub-pixel noise, and the fit returns
a valid circle with a very large radius (712 px for a 12 px expected
circle in a test image). Check the result with a tolerance (a range on
the radius, the centre's distance to the expected one) where this can
happen.

## Not yet

- A plausibility check of a find result against the expected shape
  (see the limitation above).
- An evaluation on real images. `examples/precision-measurement` uses
  the find tools on synthetic images with ground truth, in the CLI, MCP
  and the desktop (`e2e/measurement.mjs`).
- Uncertainty of fitted parameters (M7), and geometric (rather than
  algebraic) least squares for ellipses.
