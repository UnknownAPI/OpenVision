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
| `contour_area` | shoelace area of the walk through the outer boundary pixel centres | holes included; about half a perimeter smaller than `area`; 0 for a straight or diagonal line one pixel wide, a pair or a single pixel, ½ for a thin bend (the walk cuts the corner). Not the area of `outline` where that is the cells' boundary (see below) |
| `perimeter` | length of the closed walk through the outer boundary pixel centres | steps of 1 or √2 between 8-neighbouring boundary pixel centres; overestimates a smooth curve's length by up to ~8 % |
| `centroid` | mean of the pixel centres | |
| `bounds` | axis-aligned box of the pixel squares | |
| `oriented_bounds` | minimum-area rectangle around the pixel squares | rotating calipers over the convex hull; `width` is the longer side, angle in (−90°, 90°] |
| `width`, `height` | sides of `oriented_bounds` | |
| `orientation` | ½·atan2(2μ₁₁, μ₂₀ − μ₀₂) of the pixel centres | second central moments, in the frame; image axes (y down), so 45° points right and down; undefined (0) for a disc |
| `aspect_ratio` | width / height | 1 when height is 0 |
| `circularity` | 4π · contour_area / perimeter² | the isoperimetric ratio of the walk, ≤ 1; about 0.9 for a digital disc; 0 for a line or a single pixel |
| `convex_area` | area of the convex hull of the pixel squares | the hull spans the staircase of a digital curve |
| `solidity` | area / convex_area | 1 for a rectangle; about 0.96 for a digital disc of radius 20 |
| `extent` | area / (bounds width × height) | |
| `equivalent_diameter` | √(4 · area / π) | |
| `holes` | enclosed pieces of other pixels | background taken with the other connectivity (4 for an 8-connected region); other labels count as background |
| `touches_border` | a pixel on the first or last row or column | the region may be cut off |
| `outline` | outer boundary pixel centres in order (the walk), or the boundary of the pixel cells where the walk visits a pixel twice | Moore-neighbour tracing, clockwise on screen; cells for one or two pixels, lines one pixel wide, spikes and bridges (ADR 0061) |
| intensity fields | mean, min, max, standard deviation (population) of the intensity image | optional; none without an intensity image |

### Area quantities

Six different areas can be asked of a region; they legitimately differ
and no node substitutes one for another:

| Quantity | Where | Single pixel | Line 1 × 4 | 5 × 5 with a one-pixel hole |
| --- | --- | --- | --- | --- |
| Pixel count (cells with the label) | `pixel_count` (Int, not an area) | 1 | 4 | 24 |
| Occupied pixel-cell area | `area` | 1 | 4 | 24 |
| Pixel-centre contour area (the walk; holes included) | `contour_area` | 0 | 0 | 16 |
| Pixel-cell boundary area (outer boundary of the cells, holes included) | not an output; equals the area of `outline` where the outline is the cells | 1 | 4 | 25 |
| Area mapped into another frame | `area`, `contour_area` and `outline` are always in the image's frame: a mask resized or placed over its source (a low-resolution model mask) has `pixel_count` in mask cells and the areas in source units (one cell of 10 × 10 source pixels: `pixel_count` 1, `area` 100) | | | |
| Calibrated physical area | only through a valid calibration (`std.measure.*`); M7 (calibration and precision metrology) | | | |

The area of the `outline` polygon is the walk's (`contour_area`) for
a region whose walk is simple and the cells' for one whose walk is not:
the outline follows one convention or the other per region (ADR 0061).
Rules on size should use `area`. Checked case by case (single pixel,
adjacent pair, horizontal and vertical lines, diagonal, thin bend, a
region with a hole, a mask in a 10 × larger frame) by
`the_area_quantities_of_a_blob_are_kept_apart`
(`crates/ov-cli/tests/tiny_components.rs`).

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

## With OpenCV

The OpenCV extension (`--features opencv`) adds custom adapters that
produce the same types (`crates/ov-opencv/src/contours.rs`; tests in
`crates/ov-opencv/tests/contours.rs`):

| Node | OpenCV | Result |
| --- | --- | --- |
| `opencv.imgproc.connected_components` | `connectedComponentsWithStats` | the label image, renumbered to the scan order above (OpenCV's block labellers number otherwise; the test checks both agree exactly on random masks), pixel counts, bounds and centroids in the frame |
| `opencv.imgproc.find_contours` | `findContours` | `List<std.contour>`: outer boundaries only, the full tree, or two levels; points are boundary pixel centres in the frame; a contour's parent is the boundary around it, holes have odd depth |
| `opencv.imgproc.approximate_polygon` | `approxPolyDP` | a polygon within Accuracy of the original |
| `opencv.imgproc.convex_hull` | `convexHull` | a polygon |
| `opencv.imgproc.min_area_rectangle` | `minAreaRect` | `std.rotated_rectangle`, width the longer side, angle in (−90°, 90°] |
| `opencv.imgproc.min_enclosing_circle` | `minEnclosingCircle` | `std.circle` |
| `opencv.imgproc.fit_ellipse` | `fitEllipse` | the ellipse's bounding `std.rotated_rectangle` (no ellipse type yet) |
| `opencv.imgproc.fit_line` | `fitLine` | `std.line2d`, unit direction with x ≥ 0; robust metrics |
| `opencv.imgproc.contour_moments` | `moments`, `HuMoments` | area, centroid, second central moments, Hu invariants |
| `opencv.imgproc.match_shapes` | `matchShapes` | a distance, 0 for the same shape |
| `opencv.imgproc.point_in_polygon` | `pointPolygonTest` | inside (edge included) and signed distance |
| `opencv.imgproc.contour_area`, `arc_length` | `contourArea`, `arcLength` | area and length of a polygon |

A contour or a blob converts implicitly to its outline polygon, so every
polygon node takes one. Geometry passes through OpenCV as 32-bit floats:
about seven significant digits (0.001 at 10 000 frame units).

Contour conventions:

- **Closure**: every contour is closed; a single pixel is a one-point
  contour with no area and no length.
- **Orientation**: the order of points is OpenCV's (outer boundaries and
  hole boundaries run in opposite directions); areas are unsigned.
- **Holes and nesting**: with `tree`, depth 0 is an outer boundary, 1 a
  hole in it, 2 a region inside that hole, and so on; `two_level` makes a
  region inside a hole an outer boundary again; `external` gives depth 0
  only.
- **Precision**: points are exact pixel centres; with `simple` or Teh-Chin
  approximation, only corner and dominant points are kept.
- **Order**: the order OpenCV returns, deterministic for one OpenCV version
  and input; it is not a part identity.

## Markers, regions and interactive segmentation

Also custom adapters (`crates/ov-opencv/src/regions.rs`, tests in
`crates/ov-opencv/tests/regions.rs`), on the same representations:

| Node | OpenCV | Inputs and semantics | Result |
| --- | --- | --- | --- |
| `std.segment.markers` (Rust) | — | Seeds (label image, or a mask labelled with 8-connectivity), optional sure-background mask | gray32s markers: seed labels 1…n, background n + 1, 0 to decide; a pixel both seed and background is `invalid-markers` |
| `opencv.imgproc.watershed` | `watershed` | gray8 or rgb8 image, gray32s markers (0 to decide, n > 0 a seed; negative refused) | label image: each pixel the label of the seed it was reached from, −1 on the lines between regions (ignored); OpenCV's outer border relabelled from inside; Boundaries mask; region count |
| `opencv.imgproc.flood_fill` | `floodFill` (mask only) | image, seed point in its frame, lower/upper difference, connectivity, fixed (seed value) or floating (neighbour) range | gray8 mask and pixel count; the image is copied for OpenCV, never written |
| `opencv.imgproc.grab_cut` | `grabCut` | rgb8/gray8 image; exactly one of a rectangle (in the frame) or a trimap (0 background, 64 probably background, 192 probably foreground, 255 foreground) | foreground mask and the trimap of every pixel's class (to refine and rerun) |
| `opencv.imgproc.convexity_defects` | `convexHull` | a closed outline, minimum depth | `List<std.convexity_defect>`: start, end, deepest point, depth, vertex indices |

Labels from Watershed are the marker labels the caller chose, and labels
from labelling number the regions of one result: neither is the identity of
a physical part across images.

GrabCut is bounded and reproducible: Iterations (1–20) are run one OpenCV
call each with the colour models carried over, and cancellation is checked
between them; the k-means initialisation draws from OpenCV's per-thread
random generator, which the node seeds (Random Seed) right before the
call, so the same inputs give the same mask (tested). Its cost grows with
the pixel count; images above Maximum Pixels (16 Mpx by default) are
refused with `image-too-large` — crop to the region first.

Convexity defects are computed in double precision from OpenCV's hull
indices: OpenCV's `convexityDefects` takes integer points only, which
would round contours in a frame. A defect's depth is the distance from its
deepest point to the hull edge, in frame units.

Drawing these results needs nothing new. Markers and watershed labels are
label rasters (−1 lines and other negative values transparent), flood-fill
and GrabCut masks are mask rasters, a GrabCut trimap is a category raster,
and a distance transform is a field raster (ADR 0033). Each keeps the
placement of its input, so it lands where the region was taken from after
a crop or resize. A convexity defect draws as its hull edge, its depth and
its deepest point. Blobs draw their outline, centroid, orientation axis and
label. Kept and rejected blobs are separate outputs, so the viewer gives
them separate layers. A blob's bounds are a field of
it and are not drawn with the blob; `std.blob.fields` exposes them for a
rectangle overlay. Contour holes are dashed. Tested in
`segmentation_results_draw_in_place_with_the_shared_overlays`, and in the
desktop by `e2e/segmentation.mjs` and `e2e/rasters.mjs`.

A model extension (ONNX, M6.5 or later) produces the same kinds: a
foreground probability is a gray32f field, a binary decision a gray8 mask,
instance or class predictions a gray32s label image or gray8 class image,
and its regions `std.blob` values (`std.blob.make`) or contours. Nothing
here depends on how a mask or label image was produced.

## Growing regions, colours and thin edges

In every build, plain Rust (`crates/ov-std/src/grow.rs`):

| Node | What it does |
|---|---|
| `std.segment.grow` | Grows one region per seed point over touching pixels that are within a tolerance of the seed, of the mean of the region so far, or of the pixel beside them. Label images number regions by seed. A mask and a largest area can hold a region back. A seed that finds nothing has area 0. |
| `std.segment.colours` | Gives every pixel the number of the nearest of several reference colours (`std.segment.colour_class`: a colour and a tolerance), 0 where none is near enough. Distances are CIE 1976 differences in L\*a\*b\* (D65). |
| `std.segment.thin_edges` | Non-maximum suppression: keeps a gradient's magnitude where it is largest across the edge, so that the edge is one pixel wide. Takes the two signed derivatives (Sobel, Scharr), so nobody has to agree on an angle. |

Growing with the mean depends on the order pixels join in; it is breadth
first with a fixed order of neighbours, so a run repeats exactly. Lightness
is part of the colour difference: uneven light moves a surface out of its
class, and the remedy is even light or a wider tolerance, at the price of
telling less apart.

## Performance

`crates/ov-opencv/examples/segmentation_bench.rs` (release build, OpenCV
4.14.0, the Windows development machine, 2026-12-10; median of 5–21 runs,
milliseconds). Synthetic masks of 3840×2160 pixels: 24 discs of radius 200,
and a lattice of 131 657 regions of 2×2 pixels. These compare paths on one
machine; they are not a claim about an application.

| Case | 24 discs | 131 657 regions |
| --- | ---: | ---: |
| OpenCV `connectedComponentsWithStats`, direct | 10.0 | 36.3 |
| `opencv.imgproc.connected_components` node | 24.7 | 224.2 |
| `std.segment.label` (Rust) | 30.6 | 19.6 |
| blob measurements (Rust, no values) | 30.8 | 112.4 |
| `std.segment.blobs` node (label, measure, typed values) | 74.9 | 1 232.3 |
| label raster coloured (RGBA) | 20.7 | 28.8 |
| OpenCV `findContours` (tree, all points), direct | 4.0 | 450.7 |
| `opencv.imgproc.find_contours` node | 11.4 | 828.0 |

| Points | build a `std.polygon` | approxPolyDP direct / node | convexHull | minAreaRect | fitEllipse | moments + Hu |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 100 | 0.016 | 0.002 / 0.026 | 0.003 / 0.026 | 0.005 / 0.011 | 0.006 / 0.012 | 0.001 / 0.007 |
| 1 000 | 0.17 | 0.016 / 0.086 | 0.036 / 0.24 | 0.045 / 0.092 | 0.049 / 0.096 | 0.005 / 0.055 |
| 10 000 | 1.7 | 0.14 / 0.68 | 0.52 / 2.8 | 0.70 / 1.2 | 0.49 / 1.0 | 0.045 / 0.55 |
| 100 000 | 22.6 | 1.4 / 8.6 | 6.6 / 19.2 | 7.4 / 15.7 | 10.9 / 18.8 | 0.44 / 7.8 |

What the numbers say:

- The native work is a small part of the node time when results are many
  or long: a `std.polygon` costs about 0.2 µs per vertex to build and as
  much to read, because every vertex is a structure value with its frame.
  The connected-components node spends most of its time building three
  typed lists per region (131 657 regions), and Blob Analysis most of its
  time building outlines.
- Renumbering OpenCV's labels to scan order costs one pass over the label
  image (part of the 24.7 − 10.0 ms with 24 discs, together with lending
  and copying the labels out).
- Outlines, contours and point lists are stored packed (ADR 0039,
  amended by the M6-G gate): one array of coordinates per list, items built
  only when something reads them one by one. A 4096 × 3000 inspection of
  1000 parts spends 1.5 % of its run building geometry values (20 %
  before); benchmark-results.md. OpenCV adapters still build items. Until then, filter regions early (area, border) and approximate long
  contours before further geometry.
