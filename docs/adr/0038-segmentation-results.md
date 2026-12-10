# ADR 0038: Segmentation results shared by classical algorithms and models

Status: accepted (M6-E, first part)

## Context

M6-E adds classical segmentation: connected components, blob analysis,
contours, watershed, flood fill and others. Later milestones add learned
segmentation (semantic, instance, anomaly maps from ONNX models). If the two
produced different types, every downstream tool (filters, measurements,
fixtures, overlays, inspection functions) would exist twice, and a workflow
could not swap a threshold for a model. The brief also asks that label
identities above 255 survive, that background, foreground and ignored
pixels stay distinct, that connectivity is explicit and ordering
deterministic, and that results keep their frame through crops and resizes.

## Alternatives

1. **OpenCV-shaped results** (a `Mat` of labels and a stats matrix, a vector
   of point vectors with a hierarchy array) exposed by `ov-opencv`. Ties
   every consumer to OpenCV and to an optional native library; a model
   extension would have to imitate OpenCV's layouts.
2. **New raster types** (`std.mask`, `std.label_map`, `std.field`) wrapping
   images. Type-safe, but every image node (crop, resize, rotate, morphology)
   would need overloads or conversions, and the existing raster overlays
   (ADR 0033) already say what an image of values means when drawn.
3. **Images for the rasters, standard structures for the analysis**, with
   the meaning of the pixel values fixed by convention and by the raster
   kind used to draw them.

## Decision

Option 3.

- **Binary mask**: gray8, 0 outside, non-zero (255 written) inside. As
  before (`std.draw.mask`, `std.mask.*`).
- **Label image**: gray32s (gray16 and gray8 read as labels too). 0 is
  background, 1…n are regions, negative values are ignored pixels (a
  model's "don't care", a masked-out area). A label numbers a region within
  one result only: it is not an identity that persists across images or
  runs. Labelling by `std.segment.label` numbers regions in the scan order
  of each region's first pixel (row by row, top-most then left-most), with
  4- or 8-connectivity chosen explicitly; the same mask always gives the
  same labels.
- **Semantic class image**: gray8 with a palette (`categories`, ADR 0033):
  the same value means the same class everywhere.
- **Continuous field**: gray32f (`field`): distances, probabilities,
  anomaly scores; NaN is no value.
- A new raster kind `labels` and colour map `labels` draw label images
  with a deterministic colour per label, any number of labels, never
  interpolated. Category palettes stay limited to 8-bit values.
- **`std.blob`** (in `ov-std`): one measured region, with standard geometry
  fields (`std.point2d`, `std.rectangle`, `std.rotated_rectangle`,
  `std.polygon`, `std.angle`, pixel quantities) so that every geometry and
  measurement node accepts its parts. Blob analysis is plain Rust in
  `ov-std`: it works without OpenCV and on label images from any source.
- **`std.contour`**: a closed boundary with its index, parent, depth and
  whether it bounds a hole. Producers (OpenCV's `findContours`, a model's
  instance outlines) fill the same structure.
- Spatial identity: rasters are images, so crops, resizes and rotations
  keep their pixel mapping, and every measurement is taken in the frame
  through that mapping. Results are placeable over the original image.
  Label and mask images must be resampled with nearest-neighbour
  interpolation (anything else invents labels); the raster overlay refuses
  bilinear drawing for them.

## Consequences

- Nodes that produce segmentation results, classical or learned, produce
  images and these structures; consumers never care which produced them.
- Image nodes work on masks and label images unchanged. A gray32s label
  image through a node that only accepts gray8 is refused by format, not
  silently converted.
- Blob measurements are documented with their formulas and limits in
  docs/segmentation.md; area (pixel count × pixel area) and contour area
  (inside the boundary polygon) are separate fields and never substituted.

## Open questions

- Instance segmentation with overlapping instances cannot be one label
  image; a list of masks (or of `std.blob` with a mask field) is the likely
  form, to be decided with the first instance model.
- A compact geometry storage for very long contours (100k points) is not
  introduced until benchmarks justify it.
