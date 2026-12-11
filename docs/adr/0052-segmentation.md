# ADR 0052 — Semantic and instance segmentation

Status: accepted (2026-12-11, M6.5-G). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
§9. Builds on ADR 0038 (masks and labels), 0050 and 0051.

## Context

Segmentation models answer with per-pixel scores:
- a channel per class;
- one channel for a binary mask;
- per-instance masks, sometimes as coefficients over shared prototypes.

The output grid is often coarser than the model's input. OpenVision
already has the representations the classical tools consume:
- binary masks: `gray8`, 0 or 255;
- label images: `gray32s`, 0 the background;
- scalar fields: `gray32f`;
- blobs, contours, overlays and linked views that follow an image's
  placement.

## Alternatives

1. **An AI mask type.** Every classical tool would need a conversion, and
   two mask representations would drift apart.
2. **Decode into the existing representations.** Each result is an
   image placed over the image the model saw (as `ai.grid.to_image`,
   ADR 0050), so blobs, contours, measurements and overlays take it
   unchanged.

## Decision

Option 2.

- **`ai.segment.semantic`** decodes a score grid.
  - Inputs: `[C, H, W]` (leading axes of length 1 ignored) for classes, or
    `[H, W]` for one binary channel.
  - Activation: `none`, `softmax` over the classes, or `sigmoid`.
  - Classes: every pixel takes its best class (ties: the lower index). An
    optional minimum score leaves weaker pixels *unassigned*.
  - Its outputs:
    - `labels`: `gray32s` holding the class index, with `unassigned`
      (−1 by default) where no class qualifies. Class ids are kept as
      integers; colours only visualise them;
    - `confidence`: `gray32f`, the winning score;
    - `mask`: `gray8` 0/255 of one chosen class, or of every class but
      the background;
    - `cells`: per-class counts of grid cells.

    Images are placed over the reference image (scaled by its size over
    the grid's).
  - Resizing a label map uses nearest interpolation; the standard library
    refuses bilinear on `gray32s`. Continuous maps (`confidence`) may be
    interpolated. Both rules are explicit.
- **`ai.segment.prototypes`**: `[K, H, W]` prototypes and `[N, K]`
  coefficients give `[N, H, W]` instance masks, as a matrix product with an
  optional sigmoid. This is the YOLO-seg-style decoding; nothing assumes a
  family.
- **`ai.segment.instances`** turns per-instance masks into `ai.instance`s:
  - inputs: masks `[N, H, W]`, scores `[N]`, optional classes `[N]`, a
    mask threshold, a score threshold, labels;
  - each instance has an index, class, label, score, its own `gray8` mask
    placed over the reference, its area in grid cells and its bounds in
    the frame;
  - instances may overlap: each keeps an independent mask.
- **`ai.instances.flatten`** makes one label image (instance `k` →
  label `k + 1`) only with an explicit overlap policy:
  - `score`: the higher score wins a pixel;
  - `order`: the lower index wins;
  - `reject`: an overlap is an error (`overlapping-instances`).

## Consequences

- **The classical tools work on AI masks directly.** The segmentation
  demonstration is: segmentation → class mask → `std.segment.label` →
  `std.segment.blobs` → measurements → outcome, with the M6 nodes only.
- **Areas.** In grid cells here; in frame units through the blob tools,
  which follow the placement.
- **Verification without a trained network.** It uses a constructed ONNX
  segmenter: per-pixel class logits from intensity by a 1 × 1
  convolution, after 2 × 2 average pooling so that the grid is coarser
  than the input. It is labelled as constructed, not trained.

## Open questions

- Cropping instance masks to their boxes before thresholding (YOLO-seg
  does), as an option of `ai.segment.instances`.
- Run-length or sparse storage for thousands of instance masks (M9).

## Amendment (M6.5 completion): box-relative masks and stride padding

A pretrained instance segmenter was verified (Mask R-CNN R-50-FPN of the
ONNX Model Zoo, MIT; `fixtures/pretrained/README.md`). Its masks are
28 × 28 per detection, relative to the detection's box, unlike the
prototype family. `ai.segment.box_masks` pastes them on the reference
image's grid as the model card does (integer corners, inclusive box,
OpenCV's `INTER_LINEAR` resize, clipping) and gives `[K, H, W]` masks that
`ai.segment.instances` turns into instances like any others; detections
below a score threshold are dropped before pasting and `max_instances`
bounds the output. The model also needs its input padded to multiples of
32: `preprocessing.pad.multiple` of the model resource does that, after
the minimum size. Neither names a model: both are generic operations of
the families that need them.

The pasted masks are verified pixel for pixel against an independent
implementation of the model card's postprocessing on three photographs.
The masks have the model image's resolution (800 px on the short side),
not the photograph's: areas in the source frame are model-pixel areas.
