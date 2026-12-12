# Real-world industrial inspection showcase

Runnable OpenVision applications on a public, real industrial dataset
(VisA, CC BY 4.0), evaluated on held-out images with the metrics an
application engineer would ask for. They were built by using OpenVision as a
customer would: with the CLI, the MCP server and the desktop editor, and
without changing the engine. Where the platform made something hard or
impossible, the workaround is in the workflow and the reason is in
[reports/platform-assessment.md](reports/platform-assessment.md).

**Nothing in this folder is a validated production inspection.** VisA labels
whole images as normal or anomalous. The outcomes `good`, `manual_review`,
`bad` and `unknown` are an illustrative policy built on top of those labels.
Every length and area is in image pixels: VisA has no calibration, so no
millimetre is claimed anywhere.

## What is here

| Folder | Demonstration | Data | Key result (held-out evaluation profile, 50 normal + 50 anomalous) |
| --- | --- | --- | --- |
| [pcb-inspection](pcb-inspection) | Classical PCB inspection: persistent shape pattern (±180°), alignment into the board frame, golden-template comparison in a care region, ORB registration check, pin presence, hole and transducer geometry, findings list | PCB1 | balanced accuracy 0.67 (28 of 50 defective boards accepted) |
| [anomaly-inspection](anomaly-inspection) | AI-only anomaly inspection: frozen SqueezeNet features, per-cell statistics of 100 known-good references, heat map, anomalous regions measured as blobs | PCB1, capsules, candle, macaroni1 | PCB1 AUROC 0.847, candle 0.881, macaroni1 0.734, capsules 0.553 |
| [hybrid-inspection](hybrid-inspection) | **Hybrid** (Demonstration F): classical localisation and alignment, then the same AI anomaly model on the upright board, then classical measurement and explicit rules | PCB1 | **AUROC 0.914, F1 0.873, pixel Dice 0.583** (AI-only: 0.847 / 0.797 / 0.215) |
| [multi-component](multi-component) | Many parts per image: colour segmentation, watershed separation of touching capsules, the same inspection function run per capsule with `for_each`, per-capsule typed results | capsules | segmentation artefacts dominate: balanced accuracy 0.59 |
| [surface-inspection](surface-inspection) | Classical surface inspection: Otsu parts, eroded care region, `std.inspect.surface`, part count, pixel metrics against the VisA masks | candle, macaroni1 | macaroni1 AUROC 0.767, Dice 0.299 (better than the AI model's 0.015); candle AUROC 0.685 |
| [identification](identification) | Board identification: alignment, a fixture-relative crop of the printed marking, PP-OCRv5 text recognition (greedy CTC) | PCB1 | 50 of 89 localised boards read exactly "HC-SR04", 87 of 89 up to an O/0 confusion |
| [mcp-session](mcp-session) | A part-count workflow built from an empty document over MCP, recorded step by step in [reports/mcp-session.md](reports/mcp-session.md) | macaroni1 | 23 of 25 tool calls succeed; the 2 failures are deliberate mistakes, answered with structured error codes |

Full results and their interpretation: [reports/results.md](reports/results.md).
Feature coverage: [reports/feature-coverage.md](reports/feature-coverage.md)
([JSON](reports/feature-coverage.json)). Assessment of the platform, with
bug reports: [reports/platform-assessment.md](reports/platform-assessment.md).
Acceptance criteria: [reports/acceptance.md](reports/acceptance.md).
Tutorials: [hybrid walkthrough](tutorials/hybrid-walkthrough.md), [debugging exercise](tutorials/debugging.md), [demonstration sequence](tutorials/demo-sequence.md).

The PCB1 evaluation contains one central finding. In VisA PCB1, most
anomalous boards were photographed rotated by 180° and most normal ones
upright. A rule that uses no defect evidence at all ("the board is upside
down or was not found → defective") reaches a balanced accuracy of 0.85 on
the same held-out images. A score on this category can therefore come
partly from orientation. The hybrid workflow removes orientation before
the model sees the board. Among boards at the same orientation it still
reaches AUROC 0.911, against 0.838 for the AI-only workflow (see
[reports/results.md](reports/results.md#the-orientation-confound)).

## Planned: calibration and metrology (M7)

The examples above are in image pixels, because VisA has no calibration;
they stay that way. When M7 (calibration and precision metrology) is
specified, this showcase gains examples on data that comes with a
calibration:

- a calibration from images of a known target, evaluated on held-out
  views (reprojection error on views not used to estimate it);
- a part whose dimensions were measured independently, with the reference
  method and its uncertainty stated, measured through that calibration
  with its own uncertainty and compared;
- a measurement refused outside the calibration's valid region.

The data is either a public dataset whose licence allows it, or images
captured for the showcase and published with it under a stated licence.
No dataset has been selected yet. The same rules apply as here:
checksums, held-out evaluation and no tuning on evaluation images. The
plan and its open questions are in [docs/m7-baseline.md](../../docs/m7-baseline.md).

## Reproducing

Requirements: the release CLI and MCP server with OpenCV and ONNX Runtime
(see the repository's `docs/opencv.md` and `docs/onnxruntime.md`), Node 24,
about 3 GB of free disk space (1.93 GB archive, about 0.7 GB extracted for
the four categories).

```sh
# from the repository root
. native/opencv/env.sh && . native/onnxruntime/env.sh
cargo build --release -p ov-cli -p ov-mcp --features opencv,onnx

cd examples/real-world-showcase
node scripts/visa.mjs plan                 # what will be downloaded, licence, sizes
node scripts/visa.mjs fetch                # resumable; checks size and SHA-256
node scripts/visa.mjs extract              # the four selected categories only
node scripts/visa.mjs subsets              # deterministic dataset profiles (*.ovdata.json)
OV_PRETRAINED_CACHE=<cache with SqueezeNet 1.0> node scripts/prepare-models.mjs

node scripts/build-pcb.mjs && node scripts/build-anomaly.mjs && node scripts/build-hybrid.mjs \
  && node scripts/build-capsules.mjs && node scripts/build-surface.mjs && node scripts/build-ocr.mjs   # (re)generate the workflows

node scripts/run-anomaly.mjs pcb1                    # train, tune, evaluate (AI only)
node scripts/run-anomaly.mjs pcb1 --variant hybrid   # the same for the hybrid workflow
node scripts/evaluate.mjs pcb pcb-inspection/inspect_pcb.ovflow.json pcb1 evaluation
node scripts/evaluate.mjs ocr identification/read_board_marking.ovflow.json pcb1 evaluation --record text,score,localized
node scripts/benchmark.mjs
node scripts/coverage.mjs                  # feature-coverage matrix from the workflow files
node scripts/mcp-session.mjs
ov test hybrid-inspection/inspect_hybrid.ovtest.json   # and the other *.ovtest.json
```

Everything downloaded or derived (the archive, extracted images, dataset
profiles, the model resource, reference statistics, the board pattern) goes
to `cache/`, which Git ignores. The dataset is never committed.

The workflows are generated by the `scripts/build-*.mjs` scripts from a
small builder (`scripts/wf.mjs`). The builder writes ordinary format-5
workflow files and layout sidecars, which open in the desktop editor like
hand-made ones. Shared functions (localisation, alignment, feature
extraction, the anomaly map) live in `scripts/library.mjs` and are emitted
as identical subgraphs into each workflow that uses them. OpenVision has no
cross-file function library yet; see the assessment.

## Data hygiene

- **Profiles** are deterministic (SHA-256 ranking with a fixed seed) and
  disjoint where it matters: `references` (100 training normals) build
  statistics, golden images and patterns; `tuning` (10 training normals and
  10 test anomalies) chooses every threshold; `evaluation` (50 + 50 test
  images, excluding the tuning anomalies) is used only once per reported
  number.
- **Ground truth** (the VisA masks) enters only the `gt_*` nodes of the
  `evaluate_*` workflows, after the inspection's own result exists. The
  `inspect_*` workflows have no ground-truth input at all.
- **Thresholds** are chosen on the tuning profile only, by the scripts and
  recorded in each result file (`thresholds.chosen_on`). The tuning profile
  is small (20 images), and some held-out results fall far below their
  tuning results (capsules, PCB classical). Those gaps are reported as they
  are.

## Attribution

VisA dataset by Zou et al. (Amazon), CC BY 4.0
([registry](https://registry.opendata.aws/visa/),
[paper](https://arxiv.org/abs/2207.14315)). SqueezeNet 1.0 (BSD-2-Clause)
and PP-OCRv5 English mobile recogniser (Apache-2.0, PaddleOCR), as pinned in the repository's `fixtures/pretrained/manifest.json`.
