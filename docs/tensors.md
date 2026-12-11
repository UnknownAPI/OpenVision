# Tensors

Typed numbers in a shape, for inference inputs and outputs, feature maps,
scores and anything else that is not an image. Decision and alternatives:
[ADR 0046](adr/0046-tensors.md). Implemented in M6.5-A; the nodes are listed
in [standard-library.md](standard-library.md) (`std.tensor.*`).

## The value

- **Type and elements.**
  - The type is `core.tensor`. The element type and shape are run-time
    properties, like an image's pixel format.
  - Element types: `bool`, `u8`, `i8`, `u16`, `i16`, `u32`, `i32`, `u64`,
    `i64`, `f16`, `bf16`, `f32`, `f64`.
  - At most 16 axes and 4 GiB of elements. Zero-length axes and scalars
    (rank 0) are allowed.
- **Storage.**
  - Elements live in one shared, immutable, typed buffer on the host, or in
    a backend's device buffer (`DeviceTensor`).
  - A device tensor is read only by copying it to the host on request. A
    run report never does that.
- **Views share the buffer.**
  - `reshape` (of a contiguous tensor), `permute`, `squeeze`, `unsqueeze`,
    `slice`, `broadcast` and `split` copy nothing.
  - `as_host_slice` returns the buffer only for a contiguous host tensor.
    It never copies silently.
- **Optional metadata.**
  - Axis names.
  - Quantisation: scale and zero point, per tensor or per axis.
  - A placement: the frame, transforms and source of the image a tensor
    came from, and which axes are height and width.
- **Reports carry metadata only.** A run report, `ov run --json` and MCP
  show the element type, shape, bytes, device, axis names, frame and at
  most eight leading elements. Statistics are computed on request:
  `std.tensor.statistics`, `ov resource inspect`, MCP `inspect_resource`.

## Images and tensors

`std.tensor.from_image` and `std.tensor.to_image` are the only bridge
between images and tensors. Nothing converts implicitly.

| Image format | Element type | Channels |
| --- | --- | --- |
| gray8, rgb8, rgba8 | u8 | 1, 3, 4 (red first; alpha kept) |
| gray16 | u16 | 1 |
| gray32s | i32 | 1 |
| gray32f | f32 | 1 |

- **Layout.**
  - Images convert to HWC `[height, width, channel]` or CHW `[channel,
    height, width]`, with an optional leading batch axis of 1.
  - Nothing is normalised, scaled, cast or reordered. A network that wants
    BGR gets `std.tensor.gather` along the channel axis with indices
    `[2, 1, 0]`.
- **Back to an image.**
  - It works only where a format holds the element type and channel count
    exactly; anything else is `unsupported-conversion`.
  - A tensor made from an image keeps the image's frame and source.
    Permutes, batch axes and elementwise operations carry them along.
    Slicing height or width drops them, because a crop's offset is not
    recorded yet (M6.5-E).
  - The image made back from it lands in the same frame and links to the
    original's views.

## Numerical rules

- **Element types.**
  - Binary operations (`elementwise`, `compare`, `select`, `concatenate`)
    need equal element types. Mixed types are `element-type-mismatch`.
  - There is no implicit promotion: `std.tensor.cast` is the visible step
    where precision or range may change.
- **Broadcasting.** As in NumPy: shapes align at the last axis, and axes
  of length 1 repeat. A mismatch names both shapes.
- **Integers.**
  - Arithmetic is checked: `integer-overflow` and `division-by-zero`, never
    a wrapped result.
  - Division truncates toward zero.
  - `|i8::MIN|` is an overflow.
- **Floats.**
  - IEEE 754: NaN and ±∞ propagate, and division by zero gives ±∞.
  - Minimum and maximum propagate NaN.
  - `f16` and `bf16` compute in `f32` and round once (to nearest, ties to
    even). `f64` computes in `f64`.
- **`cast`.**
  - Float to integer rounds to nearest, ties to even.
  - Out-of-range values and infinities are `out-of-range` unless Saturate
    clamps them. NaN to an integer is always `out-of-range`.
  - A finite value that would become ±∞ in a narrower float is out of
    range too.
  - Bool casts to 0 and 1. Nothing casts to bool: compare or threshold
    instead.
  - Contiguous u8 → f32 has a fast path.
- **Comparisons.** Every comparison with NaN is false, except not-equal.
- **Reductions** accumulate floats in `f64` and integers exactly.

  | Operation | Result element type |
  | --- | --- |
  | sum of integers | `i64` (`u64` for `u64`), checked |
  | mean, standard deviation of integers | `f64` |
  | mean, standard deviation of floats | the input type |
  | minimum, maximum | the input type; NaN if any element is NaN |
  | `argmax`, `argmin` | `i64` |

  - The standard deviation is the population one.
  - `argmax` and `argmin` return the first index on ties; a NaN is chosen
    first, as in NumPy.
  - Minimum or maximum of no elements is `empty-reduction`.
- **Softmax** computes in `f64` with the maximum subtracted, so large
  logits do not overflow.
- **Quantisation.**
  - `quantize`: `round(x / scale) + zero_point`, ties to even, saturated
    to `u8` or `i8`. The result records its parameters.
  - `dequantize`: `scale × (q − zero_point)`, as `f32`.

Scores, softmax outputs and sigmoid outputs are numbers. Whether one is a
probability depends on how the model was trained and calibrated. The
tensor nodes never call it one.

## Files

- **Format.** A tensor is saved with the generic resource commands
  (ADR 0042). `openvision.tensor` version 1 is two files:
  - `*.ovtensor.json`: element type, shape, axis names, the data file's
    name and an FNV-1a 64 checksum of it;
  - `*.npy` beside it: NumPy format 1.0, little-endian, C order, header
    padded to 64 bytes. Format 1.0 to 3.0 is read.
- **Refused.** `bf16` (NumPy has no type code for it), Fortran order,
  big-endian data, object, string and structured types.
- **Loading.** The loader node is `core.tensor.load`. A changed data file
  is `checksum-mismatch`.

```sh
ov resource export flow.ovflow.json --output pixels --to pixels.ovtensor.json
ov resource inspect pixels.ovtensor.json --json   # shape, element, min, max, mean, NaN count
```

## Limits and what is not here

- **Speed.** Operations are straightforward single-threaded loops: no SIMD,
  no threads, no fusion (M9). See the M6.5-A table in
  [benchmark-results.md](benchmark-results.md).
- **Not represented.** No sparse, string or sequence tensors, and no
  memory-mapped storage (ADR 0046, open questions).
- **No device tensors yet.** No backend produces device tensors until
  M6.5-B/C.
