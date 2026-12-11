# Inference: numerical accuracy and limits of the results

What M6.5 verifies about the numbers its inference paths produce, how
the expected values were obtained, and what the results do **not** say.
Criterion 96 of [specifications/m6.5-deep-learning-inference.md](specifications/m6.5-deep-learning-inference.md).

## Backend correctness is not model quality

Every model in the repository is **constructed**, not trained: small ONNX
graphs written by `ov_onnx::fixtures` (a mean, a window average, a 1 × 1
convolution with fixed weights) and the programs of the example reference
backend. Their outputs can be worked out by hand, which is what makes
them useful: a test can tell whether ONNX Runtime, the adapters, the
pre- and postprocessing and the spatial mappings compute the right
numbers. They say nothing about how well a trained network would
classify, detect or segment real parts. No accuracy, recall or false
reject figure of a real model is claimed anywhere.

## How expected values are obtained

- From a formula written beside the test (softmax of hand-computed
  logits, a window mean of known pixels, the area of a contour of known
  cells), or from the ground truth an image generator draws.
- Never from the output of the implementation under test.
- Tolerances are stated per check: `1e-9` where only exact arithmetic is
  involved (coordinates mapped through a letterbox, keypoint cells);
  `1e-5` where an f32 network computes the value; wider tolerances only
  where a measurement on anti-aliased edges is involved, with the
  measured deviation written down.

## What is verified

| Area | Check | Expected | Tolerance | Where |
| --- | --- | --- | --- | --- |
| Tensors | shape operations, casts (incl. f16/bf16), reductions, softmax, sigmoid, top-K, quantisation | hand values | stated per test | `ov-std` tensor tests (M6.5-A) |
| Inference, two inputs and outputs | `y = x · scale + bias`, `total = Σ y` | totals [322.5, 655.5] | exact | `onnx_inference`, `reference_inference` |
| Classification | softmax of logits from an image mean 55/255 | 0.9670524 | 1e-5 | `classify_brightness` |
| Lower precision | f32 against 8-bit activations (QDQ, scale 0.05) | 0.967052 / 0.959303; 0.962584 / 0.953904 | 1e-5 | `compare_precision` |
| Detection | window score 230/255; box centres mapped back through the letterbox | 0.9019608; (64, 48), (16, 80) | 1e-5; 1e-9 | `detect_parts`, `letterbox_boxes` |
| Segmentation | blob centroids of the class mask in the source frame | (64, 48), (16, 80) | 1e-9 | `segment_parts` |
| Anomaly | standard score (130/255) / (√(8/3)/255) of the defect cell; a good image 2/√(8/3) | 79.596; 1.2247 | 1e-3 | `inspect_anomalies` |
| Keypoints | cell centres and the pose angle atan2(−48, 64) | (28, 68), (92, 20), −36.8699° | 1e-9 | `locate_marks` |
| Embeddings | Euclidean distance 2·√192/255 | 0.1086777 | 1e-6 | `match_parts` |
| OCR decoding | greedy CTC on hand-made score sequences | strings | exact | `ov-ai/tests/vision.rs` |
| Spatial mappings | letterbox, asymmetric padding, crops, regions, non-uniform resize, rotation, stride-8 grids | pixel positions by hand | 1e-9 | `ov-ai/tests/spatial.rs` |
| Hybrid A | plates measured after AI localisation, against the generator | centre and size, angle | 0.05 px, 0.05° | `ov-cli/tests/hybrid.rs` |
| Hybrid B | contour areas of defects of k × k cells: 4 · ((k + 1)² − 2) | 56, 92 px² | 1e-9 | `segment_and_measure` |

The suites marked with ONNX Runtime pass on Windows x64 locally and on
Linux x64, Windows x64 and macOS arm64 in CI (the ONNX Runtime job); the
OpenCV + ONNX suite (hybrid B) only locally on Windows.

## Known deviations and limits

- **GlobalAveragePool on macOS arm64.** With ONNX Runtime 1.32.0 it
  returned the background value (20/255) for a non-uniform image where
  ReduceMean returns the right mean. The classifier fixture uses
  ReduceMean; the runtime test prints the GlobalAveragePool value on that
  platform instead of asserting it (docs/onnxruntime.md, known issues).
  A trained network using GlobalAveragePool could give different numbers
  there; this was found by CI, not by a review of ONNX Runtime.
- **Lower precision changes scores.** The 8-bit-activation classifier
  differs from f32 by 0.008–0.009 in its top score on the two test
  images: same decisions there, but a threshold close to a score can
  flip. Measure any quantised model against its f32 version with the
  `compare_precision` pattern before relying on it.
- **Coarse localisation is coarse.** The constructed detector's boxes lie
  on a grid of 8 model pixels (32 source pixels in hybrid A). Positions
  used for measurement come from the classical tools, not from boxes.
- **Measurement near a defect.** In hybrid A the hole 6 px off centre is
  measured 0.25 px from its true centre (centred holes within 0.05 px);
  the measurement is still flagged out of tolerance correctly.
- **Resolution of masks.** A segmentation mask is at the resolution of
  the model's output grid, placed over the image; in hybrid B one mask
  pixel is a 2 × 2 cell. Areas and outlines are in frame units of that
  grid (worked out above), not of the source pixels.
- **No accelerator verified.** Only the CPU execution provider has run;
  device policies and fallbacks are tested with the example backend
  (ADR 0055).
- **Not covered.** Trained networks, real industrial images, detection
  metrics (IoU-based matching, AP), pixel metrics (IoU, Dice) and anomaly
  AUROC are not implemented; outcome agreement and confusion counts of a
  dataset batch are. Statistical claims from a handful of synthetic
  images would be meaningless and are not made. Annotation, dataset
  versions and evaluation dashboards belong to M8.
