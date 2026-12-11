# Walkthrough: building the hybrid PCB inspection

How [../hybrid-inspection/inspect_hybrid.ovflow.json](../hybrid-inspection/inspect_hybrid.ovflow.json)
is put together, and why each step is there. Open it in the desktop
editor to follow along. The functions it uses are in the node library
under "Subgraphs of this workflow".

![The hybrid workflow in the editor](../reports/media/hybrid-graph.png)

## 1. Localise the board classically (`locate_board`)

`std.pattern.find_shape` searches the persistent board pattern
(`cache/patterns/pcb1_board.ovpattern.json`, trained from one reference
board by `pcb-inspection/train_board_pattern.ovflow.json`) at half
resolution over ±180°. A pose exists only for one clear match. Otherwise
the image takes the `not_localized` branch and the outcome is `unknown`:
a valid result that is never accepted, not a failed run.

*Why:* VisA PCB1 boards were photographed in two orientations, and the
orientation correlates with the label. An anomaly model that sees raw
images partly learns the orientation (see
[../reports/results.md](../reports/results.md#the-orientation-confound)).

## 2. Align into the board frame (`align_board`)

The inverse of the pose becomes an affine transform, and
`opencv.imgproc.warp_affine` resamples a 1000 × 640 image whose frame is
`board` with its origin at (−500, −380). From here on every board is
upright, centred and in the same coordinates.

## 3. Describe the aligned board with a frozen CNN (`extract_features`)

`ai.preprocess` applies the model resource's own preprocessing (BGR,
mean subtraction, 448 × 448). `ai.infer` runs SqueezeNet 1.0 on ONNX
Runtime, with its outputs replaced by two intermediate feature maps.
Tensor nodes pool `fire3` 2 × 2 onto the 55 × 55 grid of `fire5` and
concatenate both: 384 features per cell.

## 4. Compare with known-good boards (`anomaly_map`)

`ai.anomaly.standard_score` gives the z-score of every feature against the
per-cell mean and standard deviation of 97 aligned references. Those
statistics are computed by
[train_aligned_statistics.ovflow.json](../hybrid-inspection/train_aligned_statistics.ovflow.json)
and saved with `ov resource export`; 3 of the 100 references cannot be
localised and are skipped by `for_each … keep: found`. The mean squared
z-score per cell is a diagonal Mahalanobis distance.

## 5. Decide and measure classically

`ai.anomaly.decode` turns the map into an image score and a mask, with
thresholds chosen on the tuning profile (image 1.69, pixel 0.84, epsilon
20). The mask is resized to the aligned board and measured by
`std.segment.label` and `std.segment.blobs`. It is resized before
labelling because of defect D1 in the assessment. The rules:

- anomalous, with a region of at least `max_review_area` px² → `bad`;
- anomalous with only small regions, or a score within 15 % below the
  threshold → `manual_review`;
- otherwise `good`.

## 6. Show it

`std.draw.heatmap` and `std.draw` produce a raster and a vector overlay in
the board frame. In the editor, show `inspect:aligned` and switch on the
`heatmap` layer:

![Aligned board with the anomaly heat map](../reports/media/hybrid-anomaly-aligned-heatmap-viewer.png)

## 7. Evaluate it honestly

[evaluate_hybrid.ovflow.json](../hybrid-inspection/evaluate_hybrid.ovflow.json)
is the same workflow plus a comparison of its mask with the VisA mask,
warped into the same board frame. `scripts/run-anomaly.mjs pcb1 --variant hybrid`
trains, tunes on the tuning profile and evaluates on the held-out
profile:

| | AUROC | F1 | Dice |
| --- | --- | --- | --- |
| AI only | 0.847 | 0.797 | 0.215 |
| Hybrid | 0.914 | 0.873 | 0.583 |

Regression cases: `ov test hybrid-inspection/inspect_hybrid.ovtest.json`.
