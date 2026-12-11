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

Alternative 5. A component whose walk through boundary pixel centres
visits a pixel twice gets as outline the boundary of its pixel cells in
the frame. Such a walk is no simple polygon. This covers one pixel, two,
any line one pixel wide (straight, diagonal or bent), a spike of two
pixels or more, and a one-pixel bridge: the walk goes out and back
there. A bent line's walk even encloses area (it cuts the inner corner),
so area is not the test. The outline is a square for
one pixel and a rectangle for a straight line. Cells joined only at a
corner (8-connectivity: a diagonal pair, a diagonal line) are walked
round together and the polygon is pinched at each shared corner: that
vertex appears twice. This is the component's exact extent; nothing is
invented. Any other component keeps the outline through boundary pixel
centres, unchanged: its walk is simple (a spike of one pixel is a vertex
of it).

The cell boundary is traced generally. The cells are the walk's pixels
and those whose centre lies inside the walk (even-odd, so a stretch
walked out and back encloses nothing; holes are filled, the outline is
the outer boundary). Then the sides of cells with no cell across them, followed clockwise from the top side of the first cell,
turning left where two cells meet at a corner only, then merged where
they run straight.

Amended twice after the showcase's verifications. At 75daafe only one
and two pixels were covered, and three collinear pixels still gave a
zero-area walk with a repeated vertex. At 173ca70 the test was a walk of
zero area, which missed a one-pixel-wide L (pixels (1,1) (1,2) (1,3)
(2,3) (3,3)): its walk encloses half a pixel and overlaps itself.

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
  every direction for both connectivities, three collinear pixels (a
  1 × 3 rectangle),
  border pixels, noise around a block, `min_area` and rejected blobs, a
  mask resized to 10 × 10 source pixels per pixel (areas 100 and 200,
  outline in source pixels); `tiny_contours_have_the_outline_of_their_cells`
  (ov-opencv); `thin_components_have_the_outline_of_their_cells`
  (ov-std: lines of 3 and 4, diagonal and anti-diagonal lines of 3, walks
  that enclose area left alone, the showcase's L);
  `tiny_components.rs` also checks the L and a block with spikes of one
  pixel (walk kept) and two (cells). The showcase reproduction passed 4 of 4
  (1 of 4 before); the showcase verified 10 of 10 independently
  (2 of 10 before) on 75daafe.
- On a mask placed in a larger frame (an anomaly map), `pixel_count`
  counts mask cells while `area` is in the frame: 23 cells can be
  4866 px². Both are correct; rules on size should use `area`.

## Area semantics (resolved at the M6.5 acceptance)

The owner asked whether `contour_area` is correct for thin shapes. It
is: it is defined as the area inside the walk through the outer boundary
pixel centres, and that is what it gives in every case. The defect was
in its wording. The descriptions of `contour_area`, `perimeter` and
`circularity` said "outer outline", but since this ADR the outline of a
thin region is its cells. They now name the walk. docs/segmentation.md,
"Area quantities", distinguishes pixel count, occupied cell area,
pixel-centre contour area, pixel-cell boundary area, area mapped into
another frame and calibrated physical area. A test checks each of them
on a single pixel, a pair, horizontal, vertical and diagonal lines, a thin
bend, a region with a hole and a scaled mask:
`the_area_quantities_of_a_blob_are_kept_apart`. No value changed.

## Open questions

- Contour area and perimeter stay those of the walk (a bent line has
  contour area 0.5 and a small circularity, a straight one 0). A
  cell-based contour area, or a separate cell-boundary area output, would
  be a compatible addition for M7 (precision metrology): it would
  change no existing value.
- Tracing cells for every component would make outlines uniform, but it
  would shift every outline by half a pixel. No example result moved
  with the rule above.

- A component's outline mixes two conventions (centres from three
  pixels, cells below). A future outline type with an explicit
  convention could make this uniform; it would be a format change.
