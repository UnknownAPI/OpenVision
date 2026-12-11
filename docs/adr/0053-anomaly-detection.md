# ADR 0053 — Anomaly detection results

Status: accepted (2026-12-11, M6.5-H). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§9. Builds on ADR 0046 to 0052.

## Context

Anomaly models answer how unusual an input is:
- an image score;
- a dense map;
- often both, relative to a reference learned from good parts. That
  reference is a memory bank, per-location statistics, or a teacher
  network.

Families differ (PatchCore, PaDiM, EfficientAD, autoencoders …). Their
scores are on different scales and are not probabilities. Inspection needs
regions with geometry, areas and decisions, and must keep raw scores,
normalised scores, threshold decisions and application outcomes apart.

## Alternatives

1. **One node per family.** It fixes graph layouts and reference formats
   that families do not share.
2. **Generic pieces.**
   - Reference data are ordinary tensor resources (ADR 0046).
   - Deviations are computed by tensor nodes or a small explicit node.
   - The map is decoded into the classical representations; regions come
     from the blob tools.

## Decision

Option 2.

- **References are resources.** A model that needs a reference stores it
  as `openvision.tensor` files beside the workflow: means and deviations
  per location, a memory bank of embeddings. It loads them with
  `core.tensor.load`, and records them in its model resource's external
  files when it has one. Statistics are computed from good samples with
  `std.tensor.stack` and `std.tensor.reduce`.
- **`ai.anomaly.standard_score`** gives `|features − mean| / (std + ε)`
  elementwise (broadcast, floats), as `f32`. It is the diagonal Gaussian
  deviation, one explicit formula, never called the deviation of any
  named family.
- **`ai.anomaly.decode`** decodes an anomaly map `[H, W]` (leading batch
  axes of length 1 ignored).
  - Normalisation is explicit: `none`, or `min_max` with given low and
    high, `(v − low) / (high − low)`, not clamped. Thresholds compare
    normalised values.
  - An optional inspection mask (`gray8`, the map's or the reference's
    size) restricts every score and region to the inspected cells.
  - Its outputs:
    - the normalised map: `gray32f`, placed over the reference;
    - the pixel mask: `gray8` 0/255, cells at or above the pixel
      threshold;
    - the raw image score: the maximum or the mean of the inspected raw
      values;
    - the normalised score;
    - `anomalous`: the normalised score at or above the image threshold;
    - the peak location as a `std.point2d` in the frame;
    - the number of mask cells.
- **Regions** come from `std.segment.label` and `std.segment.blobs` on the
  mask: area, geometry and the minimum-area filter in the frame, unchanged.
- **Keeping things apart.**
  - Raw score, normalised score, the threshold decision (`anomalous`) and
    the application outcome (a workflow's own logic) are separate values.
  - An anomaly is not called a defect, and the scores of different models
    are not compared.
  - A failed inference is an invalid run, never a score of zero.
- **Display settings** of a heatmap (colour map, range, opacity) belong to
  the raster overlays and viewers and never change workflow values.
  Thresholds are workflow inputs, changed as revisioned edits.

## Consequences

- **Real inference, constructed model.** The demonstration runs a
  constructed feature extractor (8 × 8 cell means) through ONNX Runtime.
  It uses per-cell statistics computed by a training workflow from three
  good images and saved as tensor resources. It is labelled as a
  constructed statistical model, not a trained network. It shows
  compatibility, not detection quality.
- **Memory-bank models** (nearest neighbour over embeddings) need an
  embedding distance, which comes with embeddings (M6.5-I).

## Open questions

- Score calibration against a set of good parts (a percentile as the
  `high` of `min_max`), as a node or a workflow pattern.
- Several reference resources per model version, recorded in the model
  resource (ADR 0049) rather than beside the workflow.
