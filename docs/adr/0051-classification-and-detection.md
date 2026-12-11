# ADR 0051 — Classification and detection results

Status: accepted (2026-12-11, M6.5-F). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§9. Builds on ADR 0046, 0047 and 0050.

## Context

Classification and detection models differ in their outputs: logits or
probabilities, one label or several, boxes in one of several formats,
class scores per box or one score and a class index. Workflows need
results they can measure, filter, loop over and turn into outcomes,
without mistaking a score for a probability or a class for a decision.

## Alternatives

1. **One node per model family** (YOLO v5, v8, SSD …). Each schema change
   becomes a new node, and families are assumed to share a layout they do
   not share.
2. **Generic decoders over tensors, composed with tensor nodes.**
   Family-specific layouts are rearranged by ordinary nodes (`permute`,
   `slice`, `split`) before a decoder that takes explicit inputs: the
   boxes, the scores, the box format, the activation.

## Decision

Option 2.

- **Score semantics are explicit.**
  - `ai.activation` is `none`, `softmax` or `sigmoid`, applied only when
    asked.
  - Every result carries `score_kind`:
    - `logit`;
    - `probability` for softmax output, which is a probability only if the
      model was trained and calibrated for it — the documentation says so;
    - `independent` for sigmoid output, one per class;
    - `score` for anything else.
  - Nothing calls a score calibrated.
- **`ai.class_score`**: class id, label, score, rank, `accepted`, and
  `score_kind`.
- **`ai.classify`** decodes a score vector `[C]` (or `[1, C]`).
  - Two modes:
    - `multiclass` ranks the classes;
    - `multilabel` accepts every class above its threshold.
  - Thresholds: one global, or one per class.
  - Top-K, and labels from a list or from the model resource.
  - Its outputs:
    - the classes as `ai.class_score` structures;
    - the best accepted label;
    - `unknown`: true when no class reaches its threshold. That is a valid
      answer, distinct from an inference failure, which is an invalid run.
  - A batch is decoded per item by the workflow (a loop), not hidden in
    the node.
- **`ai.detection`**: a per-run index (not an object identity), class id,
  label, score, `score_kind`, and geometry in the source frame:
  - a `std.polygon` with the four corners;
  - a `std.point2d` centre;
  - a `std.rectangle` of the axis-aligned bounds.

  These are the types the classical tools use, so crops, measurements,
  regions and fixtures take detections unchanged.
- **`ai.detect`** turns raw candidates into detections:
  1. It takes boxes `[N, 4]` in a format with scale and offset (ADR 0050).
  2. It takes either scores `[N]` with optional classes `[N]`, or class
     scores `[N, C]` (best class per row).
  3. It filters by score threshold and an optional class list.
  4. It runs NMS, across classes or per class.
  5. It stops at a maximum count.
  6. It maps the boxes through the reference image into its frame.

  Model-specific layouts (YOLO-style `[1, 4 + C, N]`, SSD-style separate
  tensors) are rearranged before it with tensor nodes; examples show how.
- **Classes are not outcomes.** Workflows map labels and scores to
  application outcomes with the existing outcome tools (M5/M6).

## Consequences

- **Decoders take tensors from any backend**, including the reference
  backend and ONNX Runtime.
- **Verification without a trained network.** The integration is verified
  with graphs constructed analytically: a brightness classifier, and a
  sliding-window detector whose scores ONNX Runtime computes. They are
  labelled as constructed and never presented as trained. Model quality is
  not claimed.

## Open questions

- Rotated boxes from models that predict an angle, and keypoints attached
  to detections (M6.5-I).
- Calibration of scores (temperature scaling) as an explicit node, when a
  workflow needs calibrated probabilities.
