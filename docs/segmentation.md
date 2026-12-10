# Segmentation and blob analysis

What masks, label images and fields mean, and how blobs are measured
(ADR 0038). Everything here is in `ov-std` (`crates/ov-std/src/segmentation.rs`)
and works without OpenCV.

## Rasters

| Result | Pixels | Values | Drawn with |
| --- | --- | --- | --- |
| Binary mask | gray8 | 0 outside, non-zero inside (255 written) | `std.draw.mask` |
| Label image | gray32s (gray16, gray8 read too) | 0 background, 1…n regions, negative ignored | `std.draw.labels` |
| Class image | gray8 | a class per value, the same everywhere | `std.draw.raster` with a palette |
| Field | gray32f (gray8) | a continuous quantity; NaN no value | `std.draw.heatmap` |

A label numbers a region of one result; it is not an identity across
images or runs. Labels are resampled only with nearest-neighbour
interpolation.

## Labelling

`std.segment.label` labels the non-zero pixels of a mask with
4-connectivity (pixels sharing an edge) or 8-connectivity (an edge or a
corner). Regions are numbered 1, 2, … in the order of their first pixel in a
row-by-row scan (smallest y, then smallest x), with a two-pass union-find;
the result is deterministic and has no limit on the number of labels other
than `i32`.

## Blob measurements

All positions and lengths are in the image's frame: pixel coordinates are
mapped through the image's pixel-to-frame mapping (a crop's offset, a
resize's scale), with pixel `(i, j)` covering the unit square at `(i, j)`
and its centre at `(i + ½, j + ½)`. Units are frame units (pixels of the
original image for an image frame); physical units only through a valid
calibration (`std.measure.*`).

| Field | Formula | Notes |
| --- | --- | --- |
| `pixel_count` | number of pixels with the label | a count |
| `area` | pixel_count × \|det\| of the pixel-to-frame map | the area the pixel squares cover |
| `contour_area` | shoelace area of the outer outline | through boundary pixel centres; holes included; about half a perimeter smaller than `area`; 0 for a one-pixel-wide region |
| `perimeter` | length of the closed outer outline | steps of 1 or √2 between 8-neighbouring boundary pixel centres; overestimates a smooth curve's length by up to ~8 % |
| `centroid` | mean of the pixel centres | |
| `bounds` | axis-aligned box of the pixel squares | |
| `oriented_bounds` | minimum-area rectangle around the pixel squares | rotating calipers over the convex hull; `width` is the longer side, angle in (−90°, 90°] |
| `width`, `height` | sides of `oriented_bounds` | |
| `orientation` | ½·atan2(2μ₁₁, μ₂₀ − μ₀₂) of the pixel centres | second central moments, in the frame; image axes (y down), so 45° points right and down; undefined (0) for a disc |
| `aspect_ratio` | width / height | 1 when height is 0 |
| `circularity` | 4π · contour_area / perimeter² | the isoperimetric ratio of the outline polygon, ≤ 1; about 0.9 for a digital disc; 0 for a line or a single pixel |
| `convex_area` | area of the convex hull of the pixel squares | the hull spans the staircase of a digital curve |
| `solidity` | area / convex_area | 1 for a rectangle; about 0.96 for a digital disc of radius 20 |
| `extent` | area / (bounds width × height) | |
| `equivalent_diameter` | √(4 · area / π) | |
| `holes` | enclosed pieces of other pixels | background taken with the other connectivity (4 for an 8-connected region); other labels count as background |
| `touches_border` | a pixel on the first or last row or column | the region may be cut off |
| `outline` | outer boundary pixel centres in order | Moore-neighbour tracing, clockwise on screen, each boundary pixel listed per visit |
| intensity fields | mean, min, max, standard deviation (population) of the intensity image | optional; none without an intensity image |

Limitations:

- Measurements come from the pixel grid: a shape's true area, perimeter and
  circularity differ from the digital ones by amounts that shrink with
  size. Small regions (tens of pixels) measure coarsely.
- With 8-connectivity the outline of a region one pixel wide visits pixels
  twice; its contour area is 0.
- The convex hull, oriented bounds and outline under a mapping with shear
  (a rotated image) are mapped exactly; pixel-count area uses the
  determinant.

## Blob analysis

`std.segment.blobs` takes a label image or a mask (labelled first),
measures every region and keeps those within every range: area,
circularity, aspect ratio, orientation (degrees), mean intensity (needs an
intensity image; without one only the default, unbounded range passes) and,
when asked, not touching the border. It then orders them (by label, area,
left to right, top to bottom; ties by label) and keeps at most Max Count.
Rejected regions are listed only when Keep Rejected is on, so production
runs keep nothing they do not publish. `std.segment.select` makes the mask
of the kept blobs.
