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

## Not yet

- Fits with other shapes (rectangles from four lines are a Find tool),
  uncertainty of fitted parameters (M7), and geometric (rather than
  algebraic) least squares for ellipses.
