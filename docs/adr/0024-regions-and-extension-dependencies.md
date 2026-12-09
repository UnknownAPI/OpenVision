# ADR 0024 — Regions of interest and extension dependencies

Status: accepted (milestone 4, increment M4.4).

## Context

Inspections look at parts of an image: a rectangle around a hole, a ring
around a bore, a polygon around a label. Criteria (roadmap M4 rows 23–28):
ROI types can be registered and inspected, bind to variables and upstream
values, follow a fixture through translation and rotation, have explicit
visibility and clipping, and rasterize to correct masks. An extension must
be able to add its own ROI shape (row 40), which means building on types
another extension (`openvision.std`) registers.

## Alternatives

**What a node takes as an ROI**

1. *One region type that every shape converts to* (chosen): `std.region`,
   a frame and polygon contours with even-odd fill. ROI nodes have a single
   `std.region` port; rectangles, rotated rectangles, circles, polygons and
   an extension's shapes reach it through implicit conversions
   (`register_conversion`), which already work for constants, variables and
   connections.
2. *A generic `R: roi` parameter with a trait-like constraint:* the type
   system has no interface constraints, and every ROI node would need to
   rasterize every shape itself.
3. *An opaque raster mask as the ROI:* loses the geometry (area, bounds,
   mapping by a transform) and ties it to one image size.

**Rasterization rule**

1. *Pixel centre inside, half-open* (chosen): deterministic, no partial
   pixels, two regions sharing an edge partition the pixels exactly.
2. *Any overlap:* neighbouring regions share pixels; the count grows with
   the perimeter.
3. *Anti-aliased coverage:* useful for sub-pixel statistics, but a mask is
   then no longer a set of pixels. Can be added as a separate node.

**Clipping**

An implicit choice is what makes ROI results silently wrong when a part
moves to the edge. The behaviour is an enum input, `std.roi.clipping`:
`clip` (default, reports the visible fraction as an output) or
`require_inside`. A region with no visible pixel fails in both modes
(`roi-outside-image`): an empty statistic would read as a measurement.

**Extension dependencies**

1. *`Extension::requires() -> Vec<ExtensionId>`, checked at load*
   (chosen): a missing dependency is `RegistryError::MissingExtension`,
   naming both, instead of an unknown-type error from inside registration.
   The default is empty, so existing extensions are unchanged.
2. *Resolve load order automatically:* hosts load extensions explicitly
   and in a fixed order today; automatic ordering is a host feature that
   can build on `requires` later.
3. *Versions in the requirement:* nothing records compatible ranges yet;
   an id without a version is honest about what is checked.

## Decision

- `std.region {frame, contours: list<std.polygon>}` with the invariant that
  every contour is in the region's frame; implicit conversions from the
  standard shapes (a circle becomes 256 vertices).
- Nodes `std.roi.mask`, `std.roi.statistics` (image, region, optional
  fixture, clipping), `std.roi.place`, `std.roi.properties` and
  `std.transform.apply_region`. A region in another frame than the image
  is placed through the fixture, which is checked against the image
  (`frame-mismatch`, `stale-fixture`). Crops are respected through the
  image origin.
- Codes `roi-empty`, `roi-outside-image`, `roi-too-large` (more than 10⁶
  pixels across, to bound memory and time).
- `Extension::requires` and `RegistryError::MissingExtension`; the example
  crate's `ExampleSpatialExtension` requires `openvision.std` and registers
  `example.annulus` with a conversion to `std.region`.

## Consequences

- Any shape an extension converts to `std.region` works with every ROI
  node, the editor's constants and variables, and (M4.V) overlays.
- A circle's region is a polygon: its area is within 0.1 % of πr², and
  masks follow the polygon, not the exact circle.
- Even-odd fill makes holes easy and self-intersecting contours
  well-defined, but a region cannot express a union of overlapping
  shapes; overlapping contours cancel.

## Open questions

- Set operations on regions (union, intersection, difference) and a
  nonzero fill rule.
- Anti-aliased coverage for sub-pixel statistics.
- Ordering extensions by `requires` in hosts, and version ranges.
