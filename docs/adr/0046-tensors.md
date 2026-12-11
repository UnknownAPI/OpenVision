# ADR 0046 — Typed tensors

Status: accepted (2026-12-11, M6.5-A). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§5 and §13.

## Context

Inference backends, decoders and AI task extensions exchange arbitrary
numerical arrays:
- model inputs and outputs;
- feature maps, logits and embeddings;
- anomaly maps.

They need:
- a value that is typed and immutable;
- compact storage that is cheap to share;
- an explicit link to images, kept separate from them.

The M6 geometry work showed that lists of structured values cost 10–27 %
of a run (ADR 0039). Extensions may depend on `ov-core` only. A tensor
produced by an ONNX backend, read by a decoder in another extension and
inspected by the CLI must therefore be an `ov-core` type.

## Alternatives

1. **A `CustomValue` registered by `ov-std`.** It needs no change to
   `Value`. But every consumer downcasts to a concrete type, and that type
   must live in a crate the consumers can name. That crate is `ov-core`
   again. Summaries would be opaque strings.
2. **A parametric type `core.tensor<element>`.** The element type would be
   known while editing. But shapes and often element types are only known
   at run time: a model's output, a `cast` configured by an enum. Every
   operation would need generic signatures, and a mismatch would surface
   as a type error instead of a diagnostic naming the element types.
3. **`Value::Tensor` and an unparameterised `core.tensor`.** Element type
   and shape are run-time properties, checked by each operation with
   stable error codes. This matches `core.image`, whose pixel format is a
   run-time property.

## Decision

Option 3.

- **`ov_core::tensor`.**
  - `Tensor` is a shared handle (`Arc`).
  - Its parts are:
    - an `ElementType` (13 kinds: `bool`, `u8`, `i8`, `u16`, `i16`, `u32`,
      `i32`, `u64`, `i64`, `f16`, `bf16`, `f32`, `f64`);
    - a shape, strides in elements and an offset;
    - storage;
    - optional metadata: axis names, quantisation, and spatial placement.
- **Host storage** is one typed, shared, immutable buffer per element type
  (`Arc<Vec<f32>>`, …). It is `Arc<Vec<T>>` rather than `Arc<[T]>`: a
  finished result is shared without the copy `Arc<[T]>` needs, which the
  benchmark showed doubled the cost of every operation.
  - It is not bytes. A backend gets `&[f32]` from a contiguous tensor
    without copying, and operations read elements without decoding bytes.
  - `f16` and `bf16` are stored as their 16-bit patterns (`u16`),
    converted in `ov-core` without a dependency.
  - `bool` is stored as `bool`.
- **Device storage** is a variant holding `Arc<dyn DeviceTensor>`.
  - It is an opaque buffer owned by a backend: device name, byte size,
    and `to_host()` when the caller asks.
  - No native object leaves its backend; ordinary values never hold one.
  - M6.5-A defines the variant and tests it with a fake device; no
    backend produces one yet.
- **Views.**
  - `reshape` of a contiguous tensor, `transpose`, `squeeze`, `unsqueeze`
    and `slice` with a positive step share the buffer: they change shape,
    strides and offset only.
  - Strides are non-negative; there are no negative-step views.
  - `contiguous()` copies when needed. `as_slice()` returns the buffer
    only when the tensor is contiguous and on the host, never by copying
    silently.
- **Limits**, checked on every construction with checked arithmetic:
  - rank ≤ 16;
  - every dimension ≥ 0 (zero-size tensors are allowed);
  - element count and byte size ≤ 4 GiB;
  - a view's largest reachable index is inside its buffer.

  Malformed metadata yields a `TensorError` with a stable code. It never
  yields an out-of-bounds read: storage is safe Rust (`unsafe` is
  forbidden), and every view is checked once when it is made.
- **`Serialize` and summaries carry metadata only** (invariant 6 extended).
  `ValueSummary::Tensor` holds:
  - the type, element type and shape;
  - the byte size and storage kind (host or the device name);
  - at most 8 leading elements.

  Statistics (minimum, maximum, mean, standard deviation, NaN and infinity
  counts) are computed only on request: `Tensor::statistics`, the
  `std.tensor.statistics` node, and the CLI and MCP inspection. A run
  report never computes them.
- **Images and tensors stay distinct.** Conversions are explicit nodes in
  `ov-std`.
  - Image to tensor, layout `hwc` or `chw`, optionally with a leading
    batch axis of 1:
    - the element type follows the pixel format: `gray8`, `rgb8` and
      `rgba8` → `u8`; `gray16` → `u16`; `gray32s` → `i32`; `gray32f` →
      `f32`;
    - channels keep their order (red first) and alpha is kept;
    - there is no normalisation and no cast.
  - Tensor to image, back:
    - only where a pixel format holds the element type and channel count
      exactly;
    - anything else is refused with `unsupported-conversion`, naming
      what would have to change (a `cast`, a channel selection).
  - The tensor keeps the image's `ImageSpatial`, with which axes are
    height and width (`TensorPlacement`). The image made back from it, or
    from a tensor computed elementwise from it, lands in the same frame.
    Operations that change the spatial axes drop the placement, unless
    they define how it maps (M6.5-E adds resize and letterbox mappings).
- **Numerical rules** (docs/tensors.md):
  - Binary operations need equal element types. Mixed types are refused
    (`element-type-mismatch`) instead of promoted: a cast is an explicit
    node.
  - Broadcasting follows NumPy's rules, and a shape mismatch names both
    shapes.
  - Integer arithmetic is checked:
    - overflow → `integer-overflow`;
    - division by zero → `division-by-zero`;
    - division truncates toward zero.
  - Float operations follow IEEE 754: NaN and infinity propagate. `f16`,
    `bf16` and `f32` compute in `f32` and round once to the element type;
    `f64` computes in `f64`.
  - `cast`:
    - out-of-range values are an error unless the node asks to saturate;
    - float to integer rounds to nearest, ties to even;
    - NaN to an integer type is always an error.
  - Reductions accumulate in `f64` (floats) or checked `i64`/`u64`
    (integers). The result element type is documented per operation:
    - sum of integers → `i64`, or `u64` for `u64` input;
    - mean and standard deviation → `f64` for integer input, else the
      input's float type;
    - minimum and maximum → the input type;
    - `argmax` and `argmin` → `i64`, the first index on ties; NaN is
      greatest.
- **`core.tensor` is persistent** through the generic resource format
  (ADR 0042):
  - `openvision.tensor` is a `*.ovtensor.json` metadata file plus a `.npy`
    companion (NumPy format 1.0, little-endian, C order). Its
    specification is public and needs no licence.
  - `core.tensor.load` is the loader. The codec and the loader are in
    `ov-core` (`ov_core::tensor_file`): the registry lets only the
    extension that registers a type register its format and loader.
  - The CLI, MCP and desktop export and reference tensors through the
    existing resource commands, with no new host code.
  - `bf16` has no NumPy type code and is refused on export
    (`unsupported-element-type`).

## Consequences

- **Every exhaustive match on `Value` gains an arm.** The hosts treat
  tensors as metadata only.
- **The frontend formats `ValueSummary::Tensor`** generically:
  `tensor f32 [1, 3, 224, 224]`. There is no per-node code.
- **Zero-copy and copies.** Image ↔ tensor in `hwc` layout copies once,
  since image rows may be padded and the buffer types differ. `chw`
  copies while transposing. Both are measured (`tensor_bench`).
- **Generic-node limits.** A tensor of one element type cannot flow into
  an operation of another without a visible `cast` node: precision and
  range are never lost silently. Typed per-model ports are the generic
  inference node's concern (ADR 0047), not the tensor's.

## Open questions

- Memory-mapped host storage for large model-adjacent tensors (a third
  storage variant) when a backend needs it.
- Sparse, string and sequence tensors are not represented. Backends
  refuse them with `unsupported-element-type` (spec §6).
- A placement for perspective mappings (homographies) arrives with
  M6.5-E if a preprocessing step needs it.
