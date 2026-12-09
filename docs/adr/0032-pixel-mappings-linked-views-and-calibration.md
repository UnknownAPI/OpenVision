# ADR 0032 — Pixel mappings, linked views and the calibration query

Status: accepted (milestone 5, criteria 9 and 24).

## Context

ADR 0023 gave every image a frame, a pixel origin and a source, and left
open that "resampling operations (resize, rotate) need a scale or full
transform in `ImageSpatial`, not just an origin". Two M5 criteria need that
now:

- **Linked views (9).** Comparing an image with its crop, a resized or
  rotated copy, a mask, a heat map, a calibrated copy, or two acquisitions
  placed in one part frame. Copying screen offsets between panes is only
  right for identical geometry, and silently linking images that merely have
  the same size pretends they are registered.
- **Measurements (24).** A viewer must know whether an image is calibrated,
  for which frame, and which measurements a mapping preserves, without
  naming any std type (`std.calibration` belongs to an extension; the
  viewer may not know it).

## Alternatives

**Pixel mapping.** (1) An origin plus a uniform scale and an angle
(a similarity, like `std.transform2d`): cannot represent a resize with
different factors along x and y. (2) **A full affine map** (chosen): covers
crops, any resize, rotations, flips and placement through any similarity;
the classification (translation, similarity, orthogonal, affine) says what
each preserves. (3) Projective or lens models: belong to calibration in
Milestone 7; nothing produces them yet.

**What relates two images.** (1) Size, frame and origin equal (what M5 had):
wrong for crops and resizes, and treats different acquisitions as
registered. (2) The frame only: two acquisitions in the default pixel frame
`image` are not registered, they merely share a name. (3) **The acquisition
first, then a named frame** (chosen): images of one source relate through
the acquisition's pixels, whatever frame they were later placed in; images
of different sources relate only through a frame other than the default.
That needs a second map per image, pixel → acquisition pixel (`to_source`),
because placing an image in a frame (`std.image.map_frame`) must not hide
that it is still a crop of the same acquisition.

**Where calibration lives.** (1) A std value next to the image: the viewer
would have to name `std.calibration`. (2) **Metadata of the image in
`ov-core`** (chosen), like frame and source: identity, version, metres per
frame unit and the unit given. Std attaches it (`std.image.calibrate` from a
`std.calibration` that now carries `id` and `version`); any extension can.

**Zoom semantics of linked views.** Same source-pixel zoom, or **same
spatial scale** (chosen): the follower's zoom is the leader's divided by the
relation's mean scale (√|det|), so both panes show the same extent of the
part. A view is never rotated: a turned image is shown turned.

## Decision

- `ov_core::Affine2 { a, b, c, d, tx, ty }` with `then`, `inverse`
  (`None` when not finite or collapsing), and classification.
  `ImageSpatial { frame, to_frame, to_source, calibration }`; `origin()` is
  `to_frame`'s translation; `resampled(new_to_old)` composes both maps for a
  pixel operation. `PixelFormat::Gray32F` holds scalar fields (NaN = no
  value).
- Std: `std.image.resize`, `std.image.rotate` (bounding box, nearest or
  bilinear, NaN outside for float fields), `std.image.map_frame` (no
  resampling; drops the calibration), `std.image.calibrate`. `crop`
  supports axis-aligned mappings; region rasterization and fixture
  localization refuse mappings they do not handle
  (`pixel-mapping-unsupported`) instead of computing wrong positions.
- `ov_session::spatial`: `relate(a, b)` → `same_acquisition`,
  `shared_frame` or `unrelated` with `images-not-registered`,
  `no-frame-relationship` or `invalid-pixel-mapping`; `a_to_b` (exact for
  every point) and a `ViewLink` (`scale`, `rotation_degrees`, `exact`,
  `approximation`). `calibration_of` → status (`calibrated`,
  `uncalibrated`, `invalid`), mapping kind, which measurements can be
  physical, and the length units of the registered length quantity types.
  `measure` → pixel values always, physical values only where exact.
  Session, Tauri and MCP (`relate_images`, `image_calibration`,
  `measure_image`) expose the same functions.
- Linked views: a pane publishes the image point at its view's centre and
  its zoom; the other maps the point through `a_to_b` and divides the zoom
  by `view.scale`. The pointer of one pane is a crosshair in the other,
  mapped exactly. Unrelated images are not linked and the pane says why; an
  explicit *Align by pixel* compares them by pixel position, labelled "not
  registered".

### Approximation policy

`a_to_b` maps every point exactly. A rectangular viewport is preserved
exactly only when `a_to_b` is a translation and uniform scale. Otherwise
the centre and the mean scale follow and the link says what does not:
a rotation (the other image appears turned by `rotation_degrees`), a
mirror, or different scales along x and y (extents along x and y differ).

### What is physical

| Measurement | Physical when calibrated and the pixel mapping is … |
| --- | --- |
| distance, perimeter, area, line angle | any affine map (exact: lengths of mapped segments, area × \|det\|, direction in the frame) |
| rectangle width and height | translation, similarity or orthogonal (axes stay perpendicular) |
| circle radius, diameter, circumference | translation or similarity (a circle stays a circle); its area under any affine map |

Uncalibrated, invalid calibration or a value the mapping does not keep:
the value is given in pixels only, with the reason.

## Consequences

- Positions found in a resized or rotated image are in the frame's
  coordinates, like positions in a crop; overlays are drawn through the
  inverse map.
- Nodes that assume unit-square pixels now say so instead of being wrong.
- Every image carries two small affine maps; summaries and `ImageInfo`
  carry them to frontends.

## Open questions

- Linking through a frame tree (two frames with a known transform) needs the
  tree to be known outside a run.
- Lens distortion, projective mappings and uncertainty: Milestone 7.
