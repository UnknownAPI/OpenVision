# Features, matching and registration

Milestone 6-F. Types and decisions are in
[ADR 0040](adr/0040-features-matches-registration.md). The Rust part
(`crates/ov-std/src/features.rs`) works in every build. The detectors,
phase correlation and ECC need the OpenCV extension
(`crates/ov-opencv/src/features.rs`).

## Pipeline

```
image ──► detector ──► keypoints, descriptors ─┐
                                               ├─► Match Features ─► Matched Points ─► Estimate Transform ─► registration
image ──► detector ──► keypoints, descriptors ─┘
```

A registration's `transform` maps the first image's frame onto the
second's. For models short of a homography, `affine` is also given. It
converts to `std.transform2d` (`std.affine2d.to_transform`) for fixtures.

## Detectors (OpenCV)

| Node | OpenCV | Descriptors |
| --- | --- | --- |
| `opencv.features2d.orb` | `ORB` (Harris score, WTA_K 2) | binary, 256 bits, Hamming, `opencv.orb` |
| `opencv.features2d.sift` | `SIFT` | float32, 128, L2, `opencv.sift` |
| `opencv.features2d.akaze` | `AKAZE` (MLDB, full size) | binary, 486 bits, Hamming, `opencv.akaze` |
| `opencv.features2d.brisk` | `BRISK` | binary, 512 bits, Hamming, `opencv.brisk` |
| `opencv.features2d.fast` | `FastFeatureDetector` (9/16) | none |
| `opencv.features2d.corners` | `GFTTDetector` (Shi-Tomasi or Harris) | none |

All of them take gray8 or rgb8 (luma) and an optional gray8 mask of the
image's size and placement. Keypoints are in the image's frame:

- OpenCV pixel centres (integers) are shifted by ½ and mapped through the
  image's placement.
- Sizes are scaled by that placement.
- Angles are turned by it.
- SIFT octaves are unpacked to signed levels.

Keypoints come strongest first, then by position, so the order is
deterministic whatever OpenCV's threads did. Descriptor rows follow the
keypoints.

FAST's non-maximum suppression keeps a pixel only if its score is
strictly above all eight neighbours. On perfectly sharp synthetic corners,
whole plateaus of equal score are therefore removed, and the test shows
this.

## Matching (Rust)

`std.features.match` is exact brute force in the descriptors' metric:

- Up to K candidates per query, with ties going to the lower train index.
- Lowe's ratio test: a query is kept only if its nearest distance is below
  Ratio × the second nearest. With no second candidate the ratio is 1, so
  the test drops the query.
- Cross Check: a query is kept only if it is also its nearest train
  descriptor's nearest query.
- Maximum Distance drops far candidates.

Errors:

- Descriptors that differ in algorithm, element, dimension or metric are
  refused with `incompatible-descriptors`.
- Malformed descriptor values are refused with `invalid-descriptors`.
- More than Maximum Comparisons (Query × Train, 100 million by default)
  fails with `too-many-comparisons`. `std.features.select` keeps the
  strongest keypoints together with their descriptor rows.

## Approximate matching (OpenCV FLANN)

`opencv.flann.match` wraps `cv::FlannBasedMatcher`. It reads and
writes the same `std.descriptors` and `std.feature_match` values as
`std.features.match`.

- Float descriptors in L2 use randomised KD-trees (Trees). Binary
  descriptors in Hamming use locality-sensitive hashing (Hash Tables, Key
  Size).
- Other float metrics are refused with `unsupported-metric`, and
  incompatible sets with `incompatible-descriptors`.
- K, Ratio and the ratio of each nearest match mean the same as in the
  exact matcher. Checks trades speed for accuracy.
- The result is approximate: a match can be missed, or may not be the true
  nearest.
- The index is built every run, after OpenCV's random generator is seeded
  from Seed. A test shows the seed decides the trees: on noisy data with
  Checks 1, the same seed repeats exactly and another seed differs.

On 400 queries against 2 000 train descriptors with known partners
(`crates/ov-opencv/tests/flann.rs`, synthetic, Windows, 2026-12-10), FLANN
found all 400 partners at the default settings, both for 64-dimension
floats with noise and for 256-bit binary rows with 8 flipped bits. Its
distances agree with the exact matcher's. The test asserts at least 95 %.

## Estimation (Rust)

`std.features.estimate_transform` estimates a translation, rigid,
similarity, affine or homography model with RANSAC:

1. Minimal samples (1, 2, 2, 3 and 4 correspondences) are drawn from a
   SplitMix64 generator seeded by Random Seed.
2. The iteration count adapts to the best inlier ratio for Confidence, and
   never exceeds Maximum Iterations. Cancellation is checked every 64
   iterations.
3. The model is refitted by least squares on the inliers. Homographies use
   normalised (Hartley) coordinates. The refit is kept only if it loses no
   inliers.

An inlier maps within Threshold of its target, in the target frame. Fewer
than Minimum Inliers, or only degenerate samples, gives an invalid
registration with a failure code, not an error.

## Dense registration (OpenCV)

| Node | Method | Score | Failure codes |
| --- | --- | --- | --- |
| `opencv.imgproc.phase_correlate` | `phaseCorrelate`, optional Hann window | peak response (0–1) | `low-score` |
| `opencv.video.find_transform_ecc` | `findTransformECC` from the identity: translation, rigid, affine, homography | correlation coefficient | `not-converged`, `low-score` |

ECC converges for small misalignments only. Use a feature-based estimate
first for large ones. Similarity is not an ECC model and is refused with
`unsupported-model`.

## Measured accuracy

Synthetic scenes are rendered analytically with 4× supersampling under
known transforms (`crates/ov-opencv/tests/features.rs`; Windows, OpenCV
4.14.0, 2026-12-10). The error is the largest distance between the
estimated and true positions of the image corners and centre. These are
synthetic and noise-free apart from quantisation. They are not a claim
about real parts.

320 × 320 scene; truth is scale 0.9, rotation 12°, shift (40, −10); RANSAC
similarity with threshold 2:

| Detector | Keypoints (model / camera) | Matches (ratio 0.8) | Inliers | RMS residual | Corner error |
| --- | --- | --- | --- | --- | --- |
| ORB | 485 / 489 | 221 | 165 | 1.19 px | 1.22 px |
| SIFT | 195 / 178 | 106 | 89 | 0.27 px | 0.13 px |
| AKAZE | 234 / 238 | 115 | 97 | 0.85 px | 0.48 px |
| BRISK | 652 / 702 | 341 | 255 | 1.09 px | 0.70 px |

Dense registration:

- Phase correlation on 128 × 128 with a true shift of (6.5, 3.25) measured
  (6.52, 3.19).
- ECC on 160 × 160, with truth of scale 1.02, rotation 2° and shift
  (3, −2), gave a corner error of:
  - affine: 0.08 px (correlation 0.995);
  - homography: 0.11 px;
  - rigid: 2.4 px, because it cannot represent the 2 % scale.

The tests assert bounds (corner error below 1.5 px for the detectors,
below 0.5 px for ECC affine and homography, phase correlation within
0.25 px) rather than these exact values.
