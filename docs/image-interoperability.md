# Image formats and interoperability

How OpenVision images are represented, what each format means, and how they
are exchanged with native libraries (OpenCV today). The decisions are in
[ADR 0036](adr/0036-image-formats-and-native-interoperability.md); ownership
in [ADR 0005](adr/0005-image-ownership.md); spatial metadata in
[ADR 0023](adr/0023-fixtures-and-image-metadata.md).

## Pixel formats

An `Image` is an immutable, reference-counted buffer of `height` rows,
`stride` bytes apart (`stride ≥ width × bytes per pixel`; bytes past a row's
pixels are padding and never read). Multi-byte values are little endian.

| Format | Bytes | Channels | Meaning | Typical producer |
| --- | --- | --- | --- | --- |
| `gray8` | 1 | 1 | 8-bit intensity; a **mask** is a `gray8` image with 0 (outside) and 255 (inside) | files, thresholds, edge detectors |
| `rgb8` | 3 | 3 | 8-bit colour, **red, green, blue** order | files, cameras |
| `rgba8` | 4 | 4 | `rgb8` with alpha | files, rendered overlays |
| `gray16` | 2 | 1 | unsigned 16-bit intensity (HDR sensors, depth) | `std.image.load` with `keep_depth` |
| `gray32s` | 4 | 1 | signed 32-bit integers: a **label map** (0 background, 1… components) or another integer result. Not an intensity | connected components (M6-E) |
| `gray32f` | 4 | 1 | a **scalar field** (distance, gradient magnitude, response, anomaly); NaN means no value | contrast maps, distance transforms |

What stays distinct:

- **Masks** are `gray8` with 0/255. A node producing a mask documents it; a
  raster overlay declares it (`RasterKind::Mask`).
- **Label maps** are `gray32s`, never `gray8`: 255 labels would not be
  enough and the values are categories, not intensities. They are
  resampled with nearest interpolation only (`unsupported-interpolation`
  otherwise) and are not shown as intensities.
- **Scalar fields** are `gray32f`; they keep their units and are never
  quantised to 8 bits on the way through a workflow. Viewers stretch them
  to gray for display only, and read exact values for the pixel inspector.
- **Numerical matrices** (homographies, camera matrices), **descriptors**
  and future **tensors** are not images and will not be given a pixel
  format: they get their own value types when the nodes that need them
  arrive (descriptors in M6-F). A `float64` image format is not added
  until an operation needs per-pixel double precision.
- There is **no BGR format**. Data in BGR order is converted to `rgb8` at
  the boundary, explicitly (see below).

## Explicit conversions

Nothing converts implicitly:

- A node that takes only some formats says so in its port description and
  refuses others with a stable code (`unsupported-format` in the standard
  library, `unsupported-pixel-format` in OpenCV nodes). The person or agent
  adds the conversion node; the workflow shows it.
- No silent normalisation, clamping, truncation or channel reordering. A
  16-bit file is loaded as 8-bit RGB **only** when `keep_depth` is off (the
  behaviour of earlier versions, kept for compatibility, and stated in the
  port description); with it on, values are unchanged.
- Resampling keeps the depth: a `gray16` image interpolates in 16 bits, a
  `gray32f` field in floats (NaN outside the source), a `gray32s` label map
  copies values (nearest only).
- Display is not conversion: previews, regions and histograms of non-8-bit
  images are derived for showing (stretched gray); the image is unchanged
  and exact values remain readable (`sample_values`).

## OpenCV matrices

`ov_opencv::interop` is the only place where images and OpenCV matrices
meet. Its contract:

| Format | OpenCV type |
| --- | --- |
| `gray8` | `CV_8UC1` |
| `rgb8` | `CV_8UC3` (R, G, B order) |
| `rgba8` | `CV_8UC4` (R, G, B, A order) |
| `gray16` | `CV_16UC1` |
| `gray32s` | `CV_32SC1` |
| `gray32f` | `CV_32FC1` |

**Into OpenCV: lending.** `lend(&image, |mat, lending| …)` gives a closure a
read-only matrix:

| Path (`Lending`) | When | Cost |
| --- | --- | --- |
| `Contiguous` | rows are packed (`stride = width × bytes`), buffer aligned for the element type | a matrix header, no pixel copied |
| `Copied` | rows are padded, or the buffer is not aligned for the element type | one copy into a packed matrix OpenCV allocates |

`lend_pointwise` adds one path, for operations that read each pixel by
itself and never extend a border (thresholds, histograms, colour
conversions):

| Path | When | Cost |
| --- | --- | --- |
| `Strided` | rows padded by a whole number of pixels, buffer aligned | a header over the full stride and a region of interest of the image's width; no pixel copied |

Why two functions: OpenCV treats a region of interest as part of its parent
matrix. A function that extends the border (a filter, morphology, a
derivative) reads the parent's pixels next to the region instead of
extrapolating, so a view over a padded buffer would read the padding as if
it were image pixels. The generated tests found this (a blurred border
containing padding bytes), and `a_neighbourhood_operation_never_sees_row_padding`
pins it: the same dilation over `lend` and `lend_pointwise` gives the
correct and the leaked result.

### The borrowing contract

| Situation | `lend` | `lend_pointwise` |
| --- | --- | --- |
| Packed rows (`stride = width × bytes per pixel`), buffer aligned for the element type | view of the image's buffer (`Contiguous`) | same |
| Rows padded by a whole number of pixels, aligned | private packed copy (`Copied`) | view of the full stride, then a region of interest of the image's width (`Strided`) |
| Rows padded by a number of bytes that is not a whole pixel, or an unaligned buffer | copy | copy |
| What the matrix covers | exactly the image's pixels; nothing outside its rows exists for OpenCV | the image's pixels, **but** OpenCV may read the parent (the padding) when it extends a border |
| Lifetime | `BoxedRef<'_, Mat>` tied to the borrow of the image: it cannot be returned from the closure or kept (a `compile_fail` doctest on `lend`), and the image cannot be dropped while it exists | same |
| Mutability | only `&` is handed out: OpenCV receives it as an input array, results go to new matrices; the image's bytes are unchanged afterwards (tests) | same |
| Shared images | clones share one `Arc` buffer; both can be lent at once as views of the same memory, and stay shared (test) | same |

Images own their buffers from offset 0: a crop is a new image with its own
packed buffer and an origin in its frame, so there is no parent buffer
beyond an image's rows except its row padding. The logical boundary of what
an operation may read is therefore the image's width × height; the only
way to cross it is OpenCV's region-of-interest border rule, which `lend`
rules out by construction.

**When `lend_pointwise` may be used.** Being called a pointwise operation
is not proof. A generated node may say `"pointwise": true`, and every
generated node, pointwise or not, has the generated test
`<node>_ignores_row_padding`: the node's result for packed rows must be
byte-for-byte equal to its results for the same pixels with 1 byte, 1 pixel
(0x00 and 0xFF), 7 pixels (0x7F) and 64 bytes (0xFF) of padding, in every
accepted format. Marking `dilate` pointwise makes that test fail (checked
2026-12-10). A hand-written adapter that uses `lend_pointwise` needs the
same test.

Tests of the contract (`ov_opencv::interop`):
`border_extending_operations_never_see_padding` (`copyMakeBorder` for
every format including gray32s, and a box filter, with constant,
replicate, reflect, reflect-101 and wrap borders, sizes 1 × 1, 2 × 3,
17 × 9 and 1031 × 517, padding of 1 byte, 1 pixel, 3 pixels and 64 bytes),
`a_strided_view_leaks_padding_into_extended_borders`,
`boundary_pixels_dilate_only_inside_the_image`,
`shared_images_are_lent_without_copies_and_stay_shared`,
`a_large_image_round_trips_with_every_padding` (2048 × 1536 rgb8 and
gray32f), plus the round-trip, pointer-identity and immutability tests;
`a_cropped_image_keeps_its_place_in_the_frame` in the generated-node tests.

**Optimisation target.** Lending a padded image to a neighbourhood
operation costs a copy (3.3 ms for a 4096 × 3000 gray8 image with 64 bytes
of padding, see Measurements). Images OpenVision creates are packed, so
this arises only for external buffers. A stride-aware path (copying with
`copyMakeBorder` into a buffer that already holds the border, or
`BORDER_ISOLATED` where OpenCV honours it) may remove it later if
profiling of real pipelines shows it matters; it must pass the same tests.

Safety of borrowed views, without `unsafe` in OpenVision:

- The crate fails to compile on big-endian targets, where a header over a
  little-endian buffer would be wrong.
- Zero copy is checked, not assumed: a lent matrix's data pointer is the
  image buffer's.

**Out of OpenCV: copying.** `image_from_mat(&mat, format)` copies a result
into a new image (row by row when the matrix is not contiguous). The matrix
type must be exactly the format's; any other type is an internal error,
never a conversion. OpenCV allocates its results and an `Image` owns its
buffer, so this copy is the one per output. The adapter that called OpenCV
then sets the spatial metadata the operation defines: a pixel-preserving
node keeps the input's frame, origin and source (`derived_from`); a
transforming node composes the mapping; a result-producing node reports
geometry in the input's frame.

**Channel order.** OpenCV assumes BGR in its colour conversions, drawing
functions and file I/O. Adapters that call those convert explicitly
(`COLOR_RGB2BGR` and back) and say so in their documentation; operations
that are channel-agnostic (filters, morphology, arithmetic) take `rgb8` as
it is.

## Measurements

`cargo run --release -p ov-opencv --features native --example interop_bench`
(4096 × 3000 pixels, median of 21 runs, OpenCV 4.14.0 static, Windows 11
development machine, 2026-12-10):

| Case | `lend` | `lend_pointwise` | lend + copy back (`lend`) |
| --- | --- | --- | --- |
| gray8, contiguous | view, 0.0001 ms | view, 0.0001 ms | 3.68 ms |
| gray8, rows padded by 64 bytes | copy, 3.31 ms | view, 0.0001 ms | 6.67 ms |
| gray16, contiguous | view, 0.0001 ms | view, 0.0001 ms | 7.48 ms |
| gray32f, rows padded by 64 bytes | copy, 13.53 ms | view, 0.0001 ms | 28.76 ms |
| rgb8, contiguous | view, 0.0001 ms | view, 0.0001 ms | 11.35 ms |
| rgb8, rows padded by 1 byte | copy, 10.31 ms | copy, 10.19 ms | 21.79 ms |

A view costs a matrix header (well under a microsecond) whatever the image
size. A copy costs roughly 1 ms per 3–4 MB here, once per padded input and
once per output image. Images OpenVision creates are packed (padding comes
only from external buffers), so the common path is a view in and one copy
out. The numbers are of one machine and one run; they show the paths, not a
performance guarantee.

## Spatial metadata through chains

Pixel coordinates follow the convention of the standard library
(`docs/standard-library.md`): pixel `(i, j)` covers `[i, i+1) × [j, j+1)`
and its centre is at `(i + ½, j + ½)`.
Every image node declares one of three spatial behaviours (M6 spec §5):

- **preserving** — the result has the input's size, frame, origin and
  source (`derived_from`): Canny, blur, threshold, morphology, colour;
- **transforming** — the result's mapping is the input's composed with the
  operation's (`Spatial::resampled`): crop, resize, rotate, flip, warp;
- **result-producing** — geometry (contours, keypoints, matches, lines) is
  expressed in the input image's frame, never in anonymous pixels.

Tests: `crates/ov-std/src/resample.rs` (mappings after resize and rotate),
`crates/ov-opencv/src/native.rs` (Canny keeps frame and source and leaves
the input untouched),
and the desktop scenario `e2e/opencv.mjs` (the edge mask is shown in the
input's frame).
