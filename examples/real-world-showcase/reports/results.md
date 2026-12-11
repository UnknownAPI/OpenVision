# Results

Every number here comes from a result file in [results/](results), produced
by the scripts named in it, from OpenVision runs (`ov run`, `ov bench`,
`ov resource export`) on VisA images. The machine: Windows 11, release build
with OpenCV and ONNX Runtime 1.32.0 (CPU), see
[results/benchmarks.json](results/benchmarks.json).

Conventions: **AUROC** is the image-level area under the ROC curve of the
workflow's score. **F1, FA, FR** are at the threshold chosen on the tuning
profile: FA (false accept) counts defective images called good, FR (false
reject) normal images not called good. **Balanced accuracy** is the mean of
the recall on defective images and on normal ones. **Dice and IoU** compare
pixels pooled over all evaluated images with the VisA masks, at the
inspection's resolution. *Flagged* means any outcome other than `good`
(the image does not pass unattended). *Rejected* means `bad` only.

## Classical vs AI vs hybrid on PCB1 (Demonstration F)

Same 100 held-out images (50 normal, 50 anomalous); every threshold chosen
on the same 20 tuning images.

| Workflow | Score | AUROC | At the threshold | Pixel Dice / IoU | Runs per image (cold `ov run` / warm) |
| --- | --- | --- | --- | --- | --- |
| Orientation only (no defect evidence) | pattern angle | — | balanced acc. 0.85 (FA 1, FR 14) | — | — |
| Classical ([inspect_pcb](../pcb-inspection/inspect_pcb.ovflow.json)) | rules | — | flagged balanced acc. 0.67 (FA 28, FR 5); rejected recall 0.20 | — | 644 ms / 287 ms |
| AI only ([inspect_anomalies](../anomaly-inspection/inspect_anomalies.ovflow.json)) | max per-cell distance | 0.847 | F1 0.797 (FA 1, FR 24) | 0.215 / 0.120 | 1415 ms / 218 ms |
| **Hybrid** ([inspect_hybrid](../hybrid-inspection/inspect_hybrid.ovflow.json)) | max per-cell distance on the aligned board | **0.914** | **F1 0.873 (FA 2, FR 12)** | **0.583 / 0.412** | 1172 ms / 478 ms |

Outcomes of the hybrid workflow: normal → good 33, manual_review 7, bad 7,
unknown 3; defective → bad 40, manual_review 1, good 1, unknown 8. The 11
`unknown` images are boards the pattern could not localise. They are never
accepted, and the AUROC ranks them as most anomalous. Those 11 images
explain the difference between the hybrid's tuning AUROC (0.99) and its
held-out AUROC.

### The orientation confound

When the board pattern is searched over ±180°, it finds 41 of the 50
anomalous evaluation boards rotated by about 180°, against 11 of the 50
normal ones; 8 anomalous and 3 normal boards are not found at all
([results/orientation-baseline-pcb1-evaluation.json](results/orientation-baseline-pcb1-evaluation.json)).
The same audit over the whole test split gave 90 of 100 anomalous at 180°
against 30 of 98 localised normals. Consequences:

- A score on PCB1 can come partly from how the boards were photographed
  rather than from defects. A model that sees the raw image can learn
  "upside down".
- Within the boards found at 180° (41 anomalous, 11 normal), the AI-only
  workflow reaches AUROC 0.838 and the hybrid 0.911. Both carry real
  defect evidence, and alignment improves it.
- The hybrid's main gain is localisation: the pixel Dice rises from 0.215
  to 0.583 because the per-cell statistics compare corresponding parts of
  the board.

This is why the hybrid design matters on real lines as well. When the
orientation of the parts varies, an anomaly model that is not aligned
learns the variation, or flags it.

## AI-only anomaly inspection on four categories (Demonstration E)

100 references from the training split; epsilon, image and pixel thresholds
from the tuning profile.

| Category | AUROC | F1 | FA | FR | Dice | IoU | Epsilon |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PCB1 | 0.847 | 0.797 | 1 | 24 | 0.215 | 0.120 | 1 |
| Candle | 0.881 | 0.810 | 3 | 19 | 0.113 | 0.060 | 1 |
| Macaroni1 | 0.734 | 0.702 | 4 | 35 | 0.015 | 0.008 | 5 |
| Capsules | 0.553 | 0.667 | 2 | 46 | 0.027 | 0.014 | 1 |

These numbers are well below what the literature reports for PaDiM-style
methods on VisA. The model is a small frozen
SqueezeNet at 448 × 448 with a diagonal Gaussian per cell. That was the
pretrained extractor available offline in the repository (WideResNet or
EfficientNet backbones are not pinned there). The candle and macaroni
pieces vary in position from image to image, which per-cell statistics do
not tolerate. Capsules vary in both number and position, so per-cell
statistics cannot describe them.

## Classical surface inspection (Demonstration D)

| Category | AUROC (defect pixels) | Flagged balanced acc. | FA | FR | Dice | IoU | Warm run |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Macaroni1 | 0.767 | 0.68 | 15 | 17 | **0.299** | 0.176 | 24 ms |
| Candle | 0.685 | 0.62 | 4 | 34 | 0.039 | 0.020 | same workflow, not benchmarked separately |

On macaroni1 the classical surface check beats the AI-only workflow on
both image AUROC (0.767 against 0.734) and pixel overlap (0.299 against
0.015), at a hundredth of its cost. Cracks and spots contrast with the
local background, while the parts move from image to image. On candles,
the wick and the rim produce contrasts as strong as the defects, and the
AI model is better.

## Multi-component capsules (Demonstration B)

| Policy | Flagged balanced acc. | FA | FR |
| --- | --- | --- | --- |
| Touching or fragmented components → manual_review (default) | 0.50 | 0 | 50 |
| Judge single capsules only | 0.59 | 1 | 40 |

The application shows the structure an engineer needs: segmentation,
watershed separation, one reusable per-capsule function run by `for_each`,
and per-capsule kind, status, reason, area, aspect ratio, solidity,
orientation, oriented bounds and surface statistics. Its accuracy is poor,
and the per-capsule reasons show why. Translucent green capsules cast
green halos and touch each other. Colour segmentation then splits some
capsules or merges others ("small", "dented outline", "fragment"), and
those artefacts are judged as defects. The tuning profile (20 images)
picked thresholds that did not hold on the held-out images. A real
application would need controlled lighting (back light), a separation
method that knows the capsule shape, or a learned instance segmenter.
OpenVision has no instance segmentation model in its pinned set.

## Speed

Warm medians from `ov bench` (one process; 10 iterations after 2 warm-up
runs): PCB classical 287 ms (the ±180° pattern search alone takes 230 ms),
AI only 218 ms, hybrid 478 ms, capsules 78 ms, surface 24 ms, the MCP-built
part count 22 ms. Cold `ov run` per image: 315 ms, 314 ms, 539 ms, 130 ms,
64 ms and 61 ms. In the warm runs the model resource is still opened on
every run (`model` ≈ 21–23 ms): opening is not cached across runs of the
same process.

## Memory

Peak working set of one cold `ov run` process (polled every 10 ms, so a
lower bound; [results/memory.json](results/memory.json)): hybrid 172 MiB
(ONNX Runtime and the 384 × 55 × 55 statistics), identification 79 MiB,
classical PCB 42 MiB, capsules 47 MiB, surface 28 MiB.

## Reproducibility notes

- All runs use the deterministic profiles in `cache/visa/extracted/<category>/*.ovdata.json`
  generated by `scripts/visa.mjs subsets`; the archive's SHA-256 is pinned
  in [../datasets/visa.manifest.json](../datasets/visa.manifest.json).
- Reference statistics take about 10 s to compute (AI only) and 45 s with
  alignment, for 100 images.
  The hybrid skips the 3 references the pattern cannot localise.
- Per-image results (scores, outcomes, pixel counts) are in each result file's
  `per_sample`.
