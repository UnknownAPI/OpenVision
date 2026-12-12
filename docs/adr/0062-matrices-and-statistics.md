# ADR 0062 — Matrices, linear algebra and statistics

Status: accepted (M7-A).

## Context

Calibration and uncertainty need matrices, and M6 deferred a matrix type
(criteria 17, 20, 22). `core.tensor` (ADR 0046) already stores typed
numbers in a shape, immutable, shared, with strides. An image is not a
matrix and a tensor of rank 2 is not necessarily one either: a batch of
two-component vectors has the same shape.

## Alternatives

1. **A new `Value` variant.** Every host, the transport and the summaries
   change for a type that only differs in meaning.
2. **Rank-2 tensors used as matrices.** No semantics: nothing says which
   operations are meant, and nothing checks finiteness.
3. **A structure around a tensor** (chosen). `std.matrix` has one field,
   `elements: core.tensor`, with an invariant.

For the algebra: own code, `faer`, `nalgebra` or a LAPACK binding. LAPACK
is native code the default build does not have. `nalgebra` is pure Rust,
Apache-2.0, mature, and has every decomposition needed. The version is
the newest whose minimum Rust version the workspace accepts.

## Decision

- `std.matrix` = `{ elements: core.tensor }`, invariant: host memory, rank
  2, at least 1 × 1, `f32` or `f64`, every element finite, at most
  16 777 216 elements. Strides are the tensor's: a transpose and a
  sub-matrix are views and share the buffer. `std.matrix.to_tensor` and
  `std.tensor.to_matrix` are explicit; the first takes the memory order
  (row- or column-major), which is how a column-major consumer is served.
- Results are always `f64`, whatever the operands: one precision for
  estimation and no silent loss.
- Every failure has a code: `matrix-shape-mismatch`, `matrix-not-square`,
  `singular-matrix`, `ill-conditioned`, `rank-deficient`,
  `not-positive-definite`, `not-symmetric`, `non-finite`,
  `too-few-observations`, `invalid-weights`. A failed operation has no
  output.
- `Solve` uses LU with partial pivoting for square systems and refuses a
  reciprocal condition number below the Maximum Condition input (default
  1e12). `Least Squares` uses the SVD and refuses a rank-deficient system
  unless the minimum-norm solution is asked for. `Inverse` exists and its
  description points to `Solve`.
- Signs of singular vectors, eigenvectors and QR are fixed (the largest
  component of each vector is positive; the diagonal of R is not
  negative), so a result does not depend on the library's convention.
- **Statistics** name their estimator: `Sample` (n − 1) or `Population`
  (n). Sample statistics of one observation are refused, not 0. Non-finite
  observations fail unless `Skip Invalid` is set, and then the count of
  the skipped ones is an output. Quantiles interpolate linearly (type 7 of
  Hyndman and Fan). The MAD is reported raw, with 1.4826 · MAD as the
  robust standard deviation for normal data.
- Transforms convert explicitly: `std.matrix.from_homography`,
  `std.matrix.to_homography` (frames are given).

## Consequences

`ov-std` gains a dependency on `nalgebra`. Another extension reads a matrix
through `core.tensor` without knowing `ov-std`. Filters with large kernels
(`ov-opencv`) take a `std.matrix`.

## Open questions

Sparse and complex matrices: no operation needs them. Distributed or GPU
algebra: M17.
