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
| Done | 120 | all |

## Interactive segmentation

**71 — done, with MobileSAM.** The owner allowed the two files on 2026-12-13;
origin, checksums and licences:
[mobilesam.md](../fixtures/pretrained/licences/mobilesam.md). They are not
committed. The constructed model stays as a test.

| Question | Answer | Evidence |
| --- | --- | --- |
| Does OpenVision run the model correctly? | yes: both parts equal an independent ONNX implementation (3.4e-6; 2.9e-4 of the scores) | `verify.mjs interactive`, 34 checks |
| Do prompts arrive where they were set? | yes, within 3e-5 pixels of Segment Anything's definition | the same |
| Does the mask lie right on the picture? | yes: IoU > 0.99999 with a reference made without OpenVision; on constructed plates exactly their 384 and 400 pixels | the same; `dataset-studio.mjs --prompts` |
| Is the encoder run once per picture? | yes: 0.7 s for a new picture, then 0.19 s per prompt; never an answer for another picture | `interactive.mjs`, `an_answer_is_kept_for_the_same_inputs_only`, `an_assistant_stays_ready_until_its_file_changes` |
| How good are the masks? | on VisA 0.963 for a melted capsule, 0.60 where one box held two things, and wrong for a shadow. Eight cases, no study | [dataset-validation](../examples/dataset-validation/README.md#pointing-at-things-with-a-trained-model) |
| Did a person approve them? | **no.** A script played the person to check the protocol | — |

Found and fixed on the way: in the editor a point given while the last one was
computed was lost, and an answer could appear after leaving the sample and
coming back (`answers the newest prompts, and none for a sample that was
left`). In the desktop it is checked in CI, with the constructed and with the
trained model; locally the desktop was not driven.

## The numbers of the boards

The report of 2026-12-12 gave balanced accuracies that do not follow from the
accepted and rejected boards beside them. Both were right: *manual review* and
*unknown* were not recognised, and the table did not say so. All counts,
recounted without OpenVision, and the metrics of the decided boards are in
[dataset-validation](../examples/dataset-validation/README.md#three-inspections-c).
Studies now have both kinds (`*_decided`), and their titles say which is which.

## Earlier deferrals

| From | What | State after M8 | Due |
| --- | --- | --- | --- |
| M6.5 95 | anomaly inspection on industrial pictures | **validated** on 100 held-out VisA boards: AUROC 0.85 and, aligned, 0.91. The results are here, the pictures are not. Contamination and borderline parts are not told apart: VisA's labels do not | **closed** by the owner on 2026-12-13, for representative real pictures. Not closed with it: contamination, borderline parts, every kind of anomaly, the false acceptance a production line needs, physical accuracy. They go on in the showcase, M8.5 and later validation |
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

This is the register of what M8 leaves open.

- Images are read as PNG, JPEG, BMP and the PNM family. TIFF, WebP, raw files
  and video are not: with acquisition, in a later milestone. A training set
  (M8.5) has to say which formats it takes.
- One program writes a dataset at a time; another one is refused, not merged.
- A PDF report is the HTML report, printed.
- Leakage checks find what they look for. They are not exhaustive, and the
  report says what was not looked at.
- The memory of a study grows with the number of samples (2.1 GiB at 100 000)
  and depends on the size of a picture. That it does not grow with the number
  of pictures was not measured separately.
- The thumbnail cache on disk has no limit; it can be deleted.
- The time the desktop needs to paint, and its own overhead, were not measured:
  M9.
- The reviewer in demonstrations A and F is a script. Its labels are no ground
  truth.
- No person has tried the editor yet.
- **Slow starts of the desktop in CI.** `large-image.mjs` and
  `vision-studio.mjs` failed once, in run 49012588176. The logs show a running
  application whose document had not loaded after 10 s; this review said
  wrongly that there was no window. Since `4a6aa7a` a scenario waits for the
  document, up to 60 s, and reports a slow start. Later runs have two or three
  in 25 starts, of 5 to 13 s, on the same machine where the others take under 3.
  The old limit would have failed them too, so it is a slow start and no hang.
  The note now says where the time went: of 18.7 s in run 49088003704, 17.8 pass
  before the browser component asks for the first script, and 0.9 in OpenVision.
  Why the component takes so long on that machine is not known. No scenario is repeated, and no check was made weaker.

## Independent verification

The showcase session was asked on 2026-12-12 to try the datasets and studies
headless. It has not answered: **no independent check of M8 took place.**

## Licences

VisA (CC BY 4.0) is used, not committed. Everything else is made by this
project.

## Verification

Windows 11, 2026-12-13, on `3673d41`. After it only documents changed.

| What | Result |
| --- | --- |
| `cargo fmt`, `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace` | 1245 passed, 0 failed, 1 ignored (it only prints a comparison) |
| `pnpm check`, `pnpm test`, `pnpm build` | clean; 375 tests in 44 files passed. A run beside a Rust build had one test time out after 5 s |
| Example suites without native libraries | 23 of 23 passed |
| `ov-opencv` with OpenCV 4.14.0 | 344 tests passed, clippy clean |
| `ov-onnx` with ONNX Runtime; hybrid tests | 18 and 7 passed |
| `ov-mcp` with OpenCV | 49 passed |
| Suites with OpenCV and ONNX Runtime | 22 of 22 passed |
| MobileSAM on seven prompts (`interactive.mjs`) | as recorded; only the times differ |
| Regression of the showcase (`cross-check.mjs`, release build) | the same as on `802e2d0`: 8 suites, 300 of 300 outcomes of three held-out evaluations, 100 of 100 transducer measurements, 3 MCP checks |

**Desktop.** The built application is driven in CI only, as the owner asked.
Run 49088003704 on `3673d41`: 14 of 14 jobs. Its log shows 25 scenarios with 652
checks in the Windows desktop job, and in the job with ONNX Runtime 98 checks of
`onnx.mjs` and 46 of `dataset-studio.mjs --prompts`. The latter fetched
MobileSAM and points with it: an object by a click, a second click that says
what is not meant, Enter, save, open again. An earlier complete run found a
fault, now fixed: a dataset opened again stayed in the editor instead of showing
its samples. The two screenshots of the MobileSAM part after refining and after
opening again were looked at by the assistant that wrote this, not by a person:
the area covers the marked object, the excluded one is not in it, and after
opening again it is listed as accepted.

**Correction.** Reports before `93b3e73` said that CI ran `calibration.mjs` and
`inference.mjs`. It did not. Since then a test fails when a scenario of
`pnpm e2e` is missing in CI.
