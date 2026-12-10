# ADR 0036: Image formats and native interoperability

Status: accepted (M6-B)

## Context

M6 brings OpenCV operations whose inputs and outputs are 16-bit images,
label maps, float fields and colour images, and the M6 specification (§5)
asks for explicit conversions, distinct semantic types, zero-copy where
safe and measured copy paths. Until now an image was `gray8`, `rgb8`,
`rgba8` or `gray32f`; 16-bit files were silently converted to 8-bit RGB on
load; the only OpenCV adapter (Canny) lent contiguous `gray8` images and
copied padded ones.

## Alternatives

1. **A generic `n`-channel, any-depth image** (depth × channels as data).
   Mirrors `cv::Mat`, but makes every node handle formats it does not
   mean to, and erases the difference between an intensity image, a label
   map and a scalar field.
2. **Separate value types for masks, label maps and fields.** Clean
   semantics, but every image node, viewer and raster overlay would need
   to accept several types; masks are already `gray8` 0/255 throughout.
3. **A small closed set of formats, each with one meaning**, plus explicit
   conversion nodes; matrices, descriptors and tensors as separate value
   types when needed.
4. For OpenCV: **always copy** into an owned `Mat` (simple, slow), or
   **lend through `unsafe` pointer constructors** (fast, forbidden here).

## Decision

- Option 3. Add `gray16` (unsigned 16-bit intensity) and `gray32s` (signed
  32-bit: label maps and integer results). Masks stay `gray8` 0/255; scalar
  fields stay `gray32f`. No BGR format: channel order is fixed per format.
  No `float64` image until an operation needs it. Matrices, descriptors and
  tensors are not pixel formats.
- No implicit conversion anywhere: nodes refuse other formats with stable
  codes; resampling keeps depth and refuses bilinear for label maps
  (`unsupported-interpolation`); `std.image.load` keeps 16-bit gray only
  with the new `keep_depth` input (default off, the old behaviour, so
  existing workflows load the same images).
- `ov_opencv::interop` lends images to OpenCV with the crate's safe
  borrowing constructors: a header over the buffer for packed rows, one
  copy otherwise (and when the buffer is not aligned for the element type).
  `lend_pointwise` also lends rows padded by whole pixels as a region of
  interest of the full stride, for operations that never read neighbours:
  OpenCV extends the border of a region with its parent's pixels, i.e. the
  padding (found by the generated tests; pinned by a test). Results are
  copied into new images whose matrix type must match the format exactly.
  Nothing of OpenCV leaves the crate.

## Consequences

- Zero copy into OpenCV for packed images of every format (and padded ones
  for pointwise operations); one copy per padded input of a neighbourhood
  operation and per output image (measured in
  `docs/image-interoperability.md`).
- Every exhaustive match on `PixelFormat` handles the new formats; display
  paths stretch them to gray, analysis (histograms, profiles) refuses them
  with `analysis-unsupported-format`, exact values remain readable.
- Extensions written against SDK 0.4 that match on `PixelFormat`
  exhaustively must add the two variants (a source-level change within the
  same SDK version, recorded in the extension SDK guide).
- The `ov-opencv` crate refuses to compile on big-endian targets.

## Open questions

- A `Matrix` value type (homographies, camera matrices) and a
  `Descriptors` type: to be designed with feature matching (M6-F).
- Whether `gray32s` should also carry signed intensity results (e.g.
  Laplacian in 16-bit signed), or a `gray16s` format is added.
- Zero-copy results (OpenCV writing into a buffer that becomes the image)
  would need an output allocator; measured cost does not justify it yet.
