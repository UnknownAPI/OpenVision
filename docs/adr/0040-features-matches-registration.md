# ADR 0040: Features, descriptors, matches and registration results

Status: accepted (M6-F, first part)

## Context

M6-F adds local features (Harris, Shi-Tomasi, FAST, SIFT, ORB, AKAZE,
BRISK), descriptor matching, and registration (feature-based, phase
correlation, ECC). Later milestones will add learned keypoints and neural
embeddings, so the results must not be OpenCV-shaped. Workflows must be
able to tell valid from invalid registrations, and must be able to
compare a registration with ground truth.

Constraints:

- Extensions depend on `ov-core` only. The OpenCV extension cannot hand a
  Rust type of its own to `ov-std`, and `ov-std` cannot downcast one. The
  types must be expressible as core values.
- Images never pass through JSON. Descriptor matrices can be large: 5 000
  × 128 floats is 2.5 MB.
- Binary and float descriptors are not interchangeable. Two binary
  descriptors of different algorithms are not comparable either.
- A run must stay bounded. Matching is quadratic, and robust estimation and
  ECC are iterative.

## Alternatives

1. **OpenCV types behind an opaque value** (`Mat`, `KeyPoint`, `DMatch`).
   This breaks ADR 0034: no native object may leave the extension. It
   would also tie matching to OpenCV.
2. **A new core matrix type** (a `Value` variant or core custom type). This
   is cleaner for descriptors, but it is an SDK capability, and every
   frontend and the serialization would need it. Nothing besides
   descriptors needs a general matrix yet.
3. **Standard structures, with the matrix as an image.** Keypoints, matches
   and registrations are `std.*` structures. A descriptor set is a
   structure holding its meaning (algorithm, element, metric, dimension,
   count) and its rows as an immutable image: gray8 rows of packed bits,
   or gray32f rows. This follows ADR 0038, which keeps bulk data in images
   and meaning in standard structures.

## Decision

Option 3.

- `std.keypoint`: position (`std.point2d` in the image's frame), size
  (diameter in frame units), angle (degrees from the frame's x axis toward
  its y axis), oriented, response and octave. Responses are comparable
  only within one detector and setting.
- `std.descriptors`: algorithm (for example `opencv.orb`, or a model id),
  element (`binary` or `float32`), metric (`hamming` for binary; `l2`, `l1`
  or `cosine` for float), dimension (bits or components), count, and
  `matrix: Optional<Image>` (none when the set is empty). Only sets that
  agree on algorithm, element, dimension and metric are matched; any
  other pair is refused with `incompatible-descriptors`.
  `std.descriptors.from_matrix` admits embeddings made elsewhere. The
  matrix is shared (`Arc`), never copied by a node that does not change
  it, and lives as long as a value holds it. It is never serialized:
  summaries show metadata.
- `std.feature_match`: query and train indices, rank, distance and
  ratio. Neither distance nor ratio is a probability.
- `std.registration`: valid, failure, model, transform
  (`std.homography`), correspondences, inliers, inlier ratio, RMS and
  maximum residual of the inliers, score, iterations and inlier mask. A
  registration that finds no acceptable transform is a result: `valid` is
  false, `failure` holds a stable code (`too-few-correspondences`,
  `too-few-inliers`, `degenerate`, `not-converged`, `low-score`), and the
  transform is the identity. Wrong inputs are errors. This keeps a
  rejected registration distinguishable from a failed run (invariant 9).
  The score depends on the producer (inlier ratio, phase-correlation
  peak, ECC coefficient) and is never a calibrated probability.
- Matching (`std.features.match`, exact brute force: kNN, ratio test,
  cross-check, maximum distance) and robust estimation
  (`std.features.estimate_transform`, RANSAC) are Rust in `ov-std`. They
  are deterministic, need no OpenCV, and work on any producer's
  descriptors and points. Bounds are explicit: Maximum Comparisons for
  matching (`too-many-comparisons`), and Maximum Iterations plus
  cancellation checks for RANSAC. RANSAC draws its samples from SplitMix64
  seeded by Random Seed.
- Detectors, phase correlation and ECC are OpenCV adapters. They build the
  standard values by id; a test checks that the registration layout
  matches ov-std's. Keypoints come out strongest first, whatever order
  OpenCV's threads produced them in.

## Consequences

- A descriptor image can be shown in the viewer as an image of bytes or
  floats. That is harmless, but its placement means nothing.
- A model extension (M6.5 or later) produces embeddings as gray32f rows
  through the same structure with `metric: cosine`, and matches them with
  the same node.
- Exact matching is quadratic: its cost grows with Query × Train, bounded
  by Maximum Comparisons. Its time is not measured yet. Use Select
  Keypoints first for large sets. FLANN (approximate) is planned, not
  implemented.
- Robust estimation runs without OpenCV, so OpenCV's
  `findHomography`/`estimateAffine2D` are excluded in the coverage
  manifest, with that reason.

## Open questions

- A general matrix type in the SDK, if later features (PCA, calibration)
  need one. Descriptors could then migrate with a workflow-format
  migration.
- Whether matches should carry the points they relate, so that they can
  be drawn as lines across two linked views.
