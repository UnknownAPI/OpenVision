# ADR 0061: Outlines of components of one or two pixels

Status: accepted (M6.5 corrective hardening, finding D1 of the real-world
showcase).

## Context

`std.segment.blobs` gives every blob an `outline` of type `std.polygon`,
traced through the centres of its boundary pixels. A component of one
pixel has one boundary pixel and one of two pixels has two, so the
outline had one or two vertices. `std.polygon` requires at least three
(an invariant the engine checks on every output), and the whole run
failed: any real mask with a noise pixel could make an inspection
invalid. `min_area` did not help once the mask was placed in a larger
frame (an anomaly map over its source image), where one pixel covers a
large area. `opencv.imgproc.find_contours` had the same defect.

## Alternatives

1. Drop blobs below three pixels. Rejected: they are valid regions;
   dropping them silently changes counts and hides defects.
2. Weaken `std.polygon` to accept fewer vertices. Rejected: every
   consumer of a polygon (area, inside tests, overlays, transforms) would
   have to handle degenerate ones, for one producer's sake.
3. Make `outline` optional. Rejected for M6.5: a breaking change of a
   public type (migration, every workflow that reads outlines) for a case
   with an exact answer.
4. A lower-dimensional outline (a point or a segment). Rejected: it
   needs a new type and still is not a polygon where one is expected.
5. **The boundary of the pixel cells** for a component with fewer than
   three boundary pixels.

## Decision

Alternative 5. A component of one or two pixels gets as outline the
boundary of its pixel cells in the frame: a square for one pixel, a
2 × 1 or 1 × 2 rectangle for a pair sharing an edge, and for a diagonal
pair (8-connectivity) the two squares joined at their shared corner
(eight vertices, that corner twice). This is the component's exact
extent; nothing is invented. Components of three or more pixels keep the
outline through boundary pixel centres, unchanged, including thin lines
(three collinear pixels walk out and back).

Pixel count, area, centroid, bounds, oriented bounds, intensity
statistics and frame are unchanged. Contour area and perimeter are still
those of the walk through centres (0 for one or two pixels), so
circularity stays 0 for them, as documented.

`opencv.imgproc.find_contours` applies the same rule to contours of one
or two pixels (its own copy: extensions share no code).

## Consequences

- No public type changes; no migration. Workflows that failed now run;
  no result that was produced before changes.
- Overlays draw a tiny region as its cells.
- Regression tests: `crates/ov-cli/tests/tiny_components.rs` (through
  the engine, so the polygon invariant is checked): one pixel, pairs in
  every direction for both connectivities, three collinear pixels,
  border pixels, noise around a block, `min_area` and rejected blobs, a
  mask resized to 10 × 10 source pixels per pixel (areas 100 and 200,
  outline in source pixels); `tiny_contours_have_the_outline_of_their_cells`
  (ov-opencv); the showcase reproduction passes 4 of 4 (1 of 4 before).

## Open questions

- A component's outline mixes two conventions (centres from three
  pixels, cells below). A future outline type with an explicit
  convention could make this uniform; it would be a format change.
