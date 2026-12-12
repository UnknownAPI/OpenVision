# Matrices and statistics

**Implemented** in `openvision.std` (ADR 0062): the type `std.matrix`, its
algebra and the statistics of lists. Pure Rust (`nalgebra`), in every build.

## The type

`std.matrix` is a structure around a two-dimensional `core.tensor` of shape
`[rows, columns]`, f32 or f64, every element finite, at most 16 777 216
elements. An image, a tensor and a matrix stay three things; the conversions
are nodes:

| From | To | Node | Copy |
| --- | --- | --- | --- |
| numbers, row after row | matrix | `std.matrix.from_values` | — |
| tensor `[r, c]` | matrix | `std.matrix.from_tensor` | shared |
| matrix | tensor, row- or column-major | `std.matrix.to_tensor` | only when not contiguous in that order |
| similarity, affine, homography | 3 × 3 matrix and its frames | `std.matrix.from_homography` | yes |
| 3 × 3 matrix and two frames | homography | `std.matrix.to_homography` | yes |

`std.matrix.transpose` and `std.matrix.part` are views: they share the
memory. Every other operation computes in f64 and gives a new f64 matrix.

## Operations

Add, subtract, scale, multiply, multiply by a vector, determinant, trace,
five norms, rank and condition number, covariance with correlation, inverse,
solve, (weighted) least squares, pseudoinverse, singular values, symmetric
and general eigenvalues, QR, Cholesky. The reference is
[standard-library.md](standard-library.md).

Use **Solve**, not Inverse, for A · X = B, and **Least Squares** for more
equations than unknowns; it works on the singular values and never forms
AᵀA, whose condition number is the square of A's.

Signs that a decomposition leaves open are fixed: the largest component of
each right singular vector and each eigenvector is positive, R's diagonal is
not negative. Singular values and symmetric eigenvalues descend.

## What is refused

A failed operation is an error with a stable code, never a matrix of zeros.

| Code | When |
| --- | --- |
| `matrix-shape-mismatch` | the sizes do not fit the operation |
| `matrix-not-square` | determinant, trace, inverse, solve, eigenvalues |
| `singular-matrix` | no unique solution exists within rounding |
| `ill-conditioned` | the condition number exceeds the input Maximum Condition (default 10¹²: four digits of f64 remain) |
| `rank-deficient` | least squares without a unique solution, unless Allow Rank Deficiency asks for the one of least norm |
| `not-symmetric`, `not-positive-definite` | symmetric eigenvalues, Cholesky |
| `non-finite` | an input or a result is NaN or infinite |
| `invalid-matrix` | not two-dimensional, empty, too large, not f32/f64 |
| `not-converged` | an iteration did not end |
| `too-few-observations`, `invalid-weights`, `length-mismatch` | statistics |

## Statistics

- **Sample or population** is an input everywhere a spread is computed.
  Sample divides by n − 1, or for weights w by V₁ − V₂/V₁ (V₁ = Σw,
  V₂ = Σw²), which is n − 1 for equal weights. The sample deviation of one
  value is absent, not 0.
- **Weights** are reliability weights: not negative, finite, not all zero,
  as many as values. Anything else is `invalid-weights`.
- **NaN and infinity** fail with `non-finite`, unless Skip Invalid is set;
  then the number left out is an output.
- **Quantiles** interpolate linearly between order statistics (type 7, the
  default of R and NumPy).
- **MAD** is the raw median absolute deviation; Robust Deviation is
  1.4826 · MAD, the standard deviation when the data are normal.
- **Residual Statistics** keeps the bias apart from the spread about it, and
  gives the RMS that contains both.

## Verification

Reference values are derived by hand or by exact rational arithmetic, not by
the library: the integer inverse, determinant (1/6 048 000) and condition
number (15 513.7387) of the 4 × 4 Hilbert matrix, the regression line of
three points, the pseudoinverse of a rank-one matrix, the covariance of a
3 × 2 table. Decompositions are checked by multiplying them back. See
`crates/ov-std/src/matrix.rs` and `statistics.rs`.

## Limits

Dense matrices on the CPU. No sparse or complex matrices; complex
eigenvalues are given as real and imaginary parts.
