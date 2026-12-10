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
it is also limited so that a straight caliper across the arc biases the
edge by at most 0.01 (a caliper of width w over an arc of radius ρ sees
it w² / (24 ρ) further in; ρ is the circle's radius, the ellipse's
smallest radius of curvature b² / a). Wider calipers, set explicitly,
average more noise but carry this bias.

Every find tool also outputs the edge points, how many calipers found an
edge and the calipers placed (as rotated rectangles in the image's frame,
drawn over the image), so a failed find shows where it looked.

Tests (`find.rs`, integrated synthetic images, no noise): a line with a
5 px notch under one caliper (the notch is an outlier, the line within
0.05 px and 0.2°); a circle (centre and radius within 0.05 px); a rotated
ellipse (axes within 0.1 px, angle within 0.3°); a rotated rectangle
(centre 0.05 px, sizes 0.1 px, angle 0.1°); a blank image and a missing
side (no geometry, statuses). No evaluation on real images yet.

## Not yet

- An evaluation on real images. `examples/precision-measurement` uses
  the find tools on synthetic images with ground truth, in the CLI, MCP
  and the desktop (`e2e/measurement.mjs`).
- Uncertainty of fitted parameters (M7), and geometric (rather than
  algebraic) least squares for ellipses.
