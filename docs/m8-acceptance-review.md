# Milestone 8 acceptance review

Review of the 120 acceptance criteria of
[specifications/m8-dataset-annotation-validation.md](specifications/m8-dataset-annotation-validation.md)
on branch `claude/m8-dataset-annotation-validation` (PR #9), 2026-12-12. Status
and evidence of every criterion are in the Milestone 8 table of
[roadmap.md](roadmap.md), the source of truth.

## What the results mean

| | Evidence | What it says |
| --- | --- | --- |
| Metrics and statistics | published examples, values by hand, second implementations ([REFERENCES.md](../crates/ov-metrics/REFERENCES.md)) | the computation is right |
| Measurement system analysis | published studies (Minitab, NIST), 200 simulated ones | the analysis is right. **No compliance with AIAG or ISO is claimed** |
| Evaluation of real inspections | 100 held-out VisA boards, 50 of them defective | how these inspections did on these pictures, with intervals |
| Physical accuracy | **none** | nothing was measured independently |
| Scale | up to 100 000 records with tiny pictures; 24 pictures of up to 4096 × 3000 | not a large collection of real pictures |

A reviewed dataset and a passed gate are evidence, not a release for
production.

## Summary

| Status | Count | Criteria |
| --- | ---: | --- |
| Done | 119 | all but the following |
| Blocked | 1 | 71: needs a download the owner has to allow |

## Interactive segmentation

**71 — blocked.** A trained interactive model was never run. Done and tested:

- the workflow contract (points, boxes and an earlier mask in, a mask out);
- `ai.prompts.to_tensors`, with values checked by hand;
- the editor, which shows the suggestion and stores it only as a proposal;
- a *constructed* ONNX model through ONNX Runtime
  (`examples/onnx-inference/segment_at_points.ovflow.json`). It segments by
  grey value and shows the path, not a model's quality.

Missing: the weights. Downloading them needs the owner's go-ahead. Chosen:
MobileSAM as ONNX (weights and code Apache-2.0, export MIT), from
`huggingface.co/t9749/mobilesam-onnx`:

| File | Bytes | SHA-256 |
| --- | ---: | --- |
| `mobile_sam_image_encoder.onnx` | 28 157 093 | `580f5fb648ea1062c0aabc26217aed56921985f03f0cbbd852bba81d760cc749` |
| `sam_mask_decoder_single.onnx` | 16 501 323 | `93915fc7c993ab9d59ab8c9ccd3bce37f7509c81ab4150a74abd4d2abbd8570d` |

Then: a workflow for both, checked against VisA's damage masks. The files
would not be committed. If the download is not wanted, 71 needs an approved
deferral; M8.5 would be the place.

## Earlier deferrals

| From | What | State after M8 | Due |
| --- | --- | --- | --- |
| M6.5 95 | anomaly inspection on industrial pictures | **validated** on 100 held-out VisA boards: AUROC 0.85 and, aligned, 0.91. The results are here, the pictures are not. Contamination and borderline parts are not told apart: VisA's labels do not | owner to confirm as closed |
| Showcase G13 | maximised viewer | **done**; a detached window is planned ([desktop.md](desktop.md)) | open |
| M7 93, 94 | independent physical reference | open. Protocol and empty study tables exist | M12 at the latest |
| M6.5 67 | trained industrial anomaly families | open | M8.5 |
| M6.5 92 | inference extension loaded dynamically | open | M11 |

The others in [m7-acceptance-review.md](m7-acceptance-review.md#all-approved-deferrals-so-far)
are unchanged.

## What the real pictures showed

- **In VisA PCB1 the orientation of the board gives the label away** (balanced
  accuracy 0.85 without looking at a defect), and so does the share of black
  pixels. No inspection of the showcase beats that rule.
- Aligning first rejects 34 points fewer good boards. Its higher AUROC is not
  shown to be more than luck with 100 pictures.
- One of 50 defective boards accepted still allows a share of up to 10 %.
- Covering a twentieth of the picture is enough to lose boards.

Details: [examples/dataset-validation](../examples/dataset-validation/README.md).

## Known limits

- Images are read as PNG, JPEG, BMP and the PNM family. TIFF, WebP, raw files
  and video are not.
- One program writes a dataset at a time; another one is refused, not merged.
- A PDF report is the HTML report, printed.
- Leakage checks find what they look for. They are not exhaustive, and the
  report says what was not looked at.
- The memory of a study grows with the number of samples (2.1 GiB at 100 000)
  and depends on the size of a picture. That it does not grow with the number
  of pictures was not measured separately.
- The thumbnail cache on disk has no limit; it can be deleted.
- The time the desktop needs to paint, and its own overhead, were not measured.
- The reviewer in demonstrations A and F is a script. Its labels are no ground
  truth.
- No person has tried the editor yet.
- `large-image.mjs` and `vision-studio.mjs` each once found no window at the
  start in CI. The cause is not known.

## Independent verification

The showcase session was asked on 2026-12-12 to try the datasets and studies
headless. It has not answered: **no independent check of M8 took place.**

## Licences

VisA (CC BY 4.0) is used, not committed. Everything else is made by this
project.

## Verification

Windows 11, 2026-12-12. Rust on `eaf48a1`; after it only the desktop, its
scenarios and documents changed. Frontend on `ee6499e`.

| What | Result |
| --- | --- |
| `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 1243 passed, 0 failed, 1 ignored (it only prints a comparison) |
| `pnpm check`, `pnpm test`, `pnpm build` | clean; 374 tests in 44 files passed |
| Example suites without native libraries | 23 of 23 passed |
| `ov-opencv` with OpenCV 4.14.0 | 344 tests passed, clippy clean |
| `ov-onnx` with ONNX Runtime; hybrid tests | 18 and 7 passed |
| `ov-mcp` with OpenCV | 49 passed |
| Suites with OpenCV and ONNX Runtime | 22 of 22 passed |

**Desktop.** The built application is driven in CI only, as the owner asked.
Run 49032908656 on `ee6499e`: 14 of 14 jobs; `dataset-studio.mjs` passed with 34
checks, `hidpi.mjs` with 109. Its first complete run found a fault, now fixed: a
dataset opened again stayed in the editor instead of showing its samples.
Nobody has looked at the screenshots CI made.

**Correction.** Reports before `93b3e73` said that CI ran `calibration.mjs` and
`inference.mjs`. It did not. Since then a test fails when a scenario of
`pnpm e2e` is missing in CI.
