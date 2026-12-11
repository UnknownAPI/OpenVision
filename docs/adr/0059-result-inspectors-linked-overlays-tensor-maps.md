# ADR 0059 — AI result inspectors, linked overlays, tensor histograms and feature maps

Status: accepted (2026-12-11, M6.5 desktop integration). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
"Desktop" (tensor inspector, AI result inspectors, spatial interaction).
Resolves open questions of ADR 0056.

## Context

ADR 0056 drew detections, instances and keypoints as overlays and gave a
bounded tensor window, and left open: histograms and feature maps of a
selection, inspectors for results beyond the generic value tree, and the
link between an inspector row and its overlay. The acceptance brief asks
for all three, without serialising large tensors and without
materialising a tensor because an inspector is open.

## Alternatives

- **An index field on `Overlay`.** Rejected: extensions build `Overlay`
  literally; a new field would break them for a frontend concern.
- **Feature maps as images of the run** (an image value per map).
  Rejected: an image handle suggests a picture of the scene and would be
  kept with the run; a map is computed when asked and forgotten.
- **Inspectors per node type.** Rejected by invariant 3; inspectors are
  keyed by data type, like the existing `typeInspectors`.

## Decision

1. **Overlay items.** `OverlayResolver::overlay_items` (and
   `Registry::overlay_items`) returns each overlay with the index of the
   list item it was drawn from when the value is a list whose type draws
   nothing itself. The session publishes the indices beside the overlays
   (`OutputView::overlay_items`). `Overlay` is unchanged.
2. **Linked selection.** The desktop keeps one emphasised item (run value
   key and item index) as presentation state, cleared when a run replaces
   the values. The viewer draws that item's overlays on top in a thick
   amber style; a click on an overlay of a list item emphasises it; a
   result table row does the same and shows the emphasised row.
3. **List inspectors.** A frontend registry `listInspectors`, keyed by the
   type of a list's items, shows a list in place of the generic tree. The
   AI result types register tables through it (`inspectors/ai/register.ts`,
   as an extension package would): `ai.class_score` (rank, class, score
   bar with its kind, "unknown" when no class reached the threshold,
   classes below it shown apart and hideable), `ai.detection` (class,
   score, centre, size), `ai.instance` (class, score, mask cells — cells
   of the model's grid, not a source-resolution area), `ai.keypoint`
   (name, point, score, visibility). Every value is the decoded one.
   Amended (M6.5 completion): three decoders gained structured outputs
   so their results are tables too, not only images and scalars —
   `ai.segment.semantic` `classes` (`ai.class_area`: class, label,
   cells, share, pixels = cells × one cell's area, mean winning score;
   an area at the model's resolution, not a source-resolution
   segmentation), `ai.anomaly.decode` `regions` (`ai.anomaly_region`:
   8-connected regions of the thresholded map, peak and mean normalised
   score, cells, pixels, bounds in the frame; drawn and linked like a
   detection, at most 1000) and `ai.ocr.ctc_decode` `characters`
   (`ai.ocr_character`: character, class, time step, position along the
   line, score of its step).
4. **Tensor window additions.** `TensorWindow` gains the whole tensor's
   element strides, its storage (`host`, `host view`, `device <name>`)
   and a 32-bin histogram of the finite elements of the selection
   (`Tensor::histogram`); NaN and infinities stay in the statistics.
5. **Feature maps.** `Tensor::feature_map(index, max_side)` turns a
   two-axis selection into at most 256 × 256 block means with the finite
   range; `Session::tensor_feature_map`, the desktop's "Map" (grey levels,
   labelled as numbers, magenta where a block has no finite element) and
   MCP `inspect_tensor` with `map`. Only the selection is read.

## Consequences

- `pnpm e2e:onnx` checks on the built application: the detection table,
  a row emphasising its box, a click on a box emphasising its row, the
  classes present of the segmentation example, an anomaly region's row
  emphasising its box, the
  input tensor's storage, strides, histogram and statistics (mean 55/255,
  the image mean the classifier sees) and its feature map.
- A device tensor is still copied whole to the host for a window or a map
  (`transferred_bytes` says so); host tensors are read through views.

## Open questions

- An OCR character's position is along the model input (time steps), not
  a box in the image: a recogniser gives no character geometry.
- Anomaly regions are boxes of the map's cells, not contours; the label
  and score maps stay raster overlays.
- Binary export of a tensor is the existing resource export
  (`openvision.tensor`, `.npy` companion); a selection is not exported
  separately.
