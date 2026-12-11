# ADR 0050 — Preprocessing and postprocessing with spatial provenance

Status: accepted (2026-12-11, M6.5-E). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§8. Builds on ADR 0032 (image spatial metadata), ADR 0046 (tensors) and
ADR 0047 (inference).

## Context

A model sees a resized, letterboxed, cropped or rotated copy of a
camera image, and answers in the coordinates of its input or of a coarser
output grid. Mapping a detection back by "multiplying by width and
height" breaks as soon as there is padding, a crop, a region of interest
or a fixture. Images already carry their placement: `ImageSpatial`
records the pixel-to-frame and pixel-to-source maps, composed by every
pixel operation. Tensors made from images keep it (`TensorPlacement`).

## Alternatives

1. **An AI-specific "letterbox info" record** passed from preprocessing to
   decoders. It would be a second coordinate system beside frames,
   fixtures and linked views.
2. **Reuse `ImageSpatial`.**
   - Each preprocessing step is an image operation that composes the
     map, like crop, resize and rotate already do.
   - Decoders map model-input pixel coordinates through the input image's
     `to_frame` into the image's frame: the camera's, a fixture's, a
     part's.
   - An output grid is placed by scaling the input image's map.

## Decision

Option 2.

- **Pixel convention** (as ADR 0032).
  - Pixel `(i, j)` covers the unit square from `(i, j)`; its centre is at
    `(i + ½, j + ½)`.
  - Box and point coordinates a model gives are continuous pixel
    coordinates of its input image in that convention. A model that uses
    another convention (centres at integers, normalised 0–1) is converted
    explicitly: `ai.boxes.convert` has `scale_x`, `scale_y`, `offset_x`
    and `offset_y` inputs, and nothing is assumed.
- **Preprocessing in `ov-std`**, as image operations whose results keep
  frame and source:
  - `std.image.letterbox`: scale to fit, keeping the aspect ratio, then
    pad. The fill value is given, not assumed. With an odd leftover the
    extra pixel goes to the right and the bottom.
  - `std.image.pad`;
  - `std.image.center_crop`;
  - the existing `std.image.crop` (regions of interest), `resize` and
    `rotate`, and `map_frame` (fixtures).

  The steps to a tensor (layout, channel order, cast, scale, normalise)
  stay the explicit tensor nodes of ADR 0046. Every effective setting is a
  visible input.
- **Postprocessing in `openvision.ai`:**
  - `ai.boxes.convert`: `xyxy`, `xywh` or `cxcywh` with scale and offset,
    to `xyxy` in pixels.
  - `ai.nms`, non-maximum suppression:
    - it keeps boxes with score ≥ threshold in descending score order,
      lower index first on ties;
    - it drops a box whose IoU with a kept box exceeds the IoU threshold;
    - with `classes` it compares only boxes of the same class;
    - it stops at `max_count`;
    - it returns the indices (`i64`). Boxes with no area overlap nothing.
  - `ai.boxes.to_frame`: `xyxy` boxes in a reference image's pixels to
    polygons (4 corners) and centres in that image's frame, exact under
    any affine placement (a rotated fixture gives turned quadrilaterals).
  - `ai.points.to_frame`: `[N, 2]` points to `std.point2d`.
  - `ai.grid.to_image`: a 2-D output grid as a `gray32f` image placed over
    the reference image (scaled by its size over the grid's). The
    existing raster tools, overlays and linked views then align it with
    the source.
- **Errors.** A reference whose map is not invertible, or a box tensor
  that is not `[N, 4]`, is an error with a stable code. It never gives a
  plausible wrong position.

## Consequences

- **No new coordinate system.** Fixtures, crops, rotations and linked
  views work for AI results exactly as for classical ones.
- **Spatial tests.** Spatial correctness is tested by drawing a known
  shape in a source image, preprocessing it several ways, finding it in
  the preprocessed image's pixels, and mapping it back:
  - non-square images;
  - letterbox with asymmetric padding;
  - odd sizes;
  - regions of interest;
  - a rotated fixture;
  - output grids coarser than the input.
- **Model-specific decoders** (YOLO-style, SSD-style, segmentation and
  anomaly heads) are compositions of these nodes and of tensor nodes, or
  task nodes in M6.5-F to I. None is built into the engine.

## Open questions

- Perspective placements (a homography) for images rectified by one.
- Batches of several images, each with its own placement (a tensor
  placement per batch item).
