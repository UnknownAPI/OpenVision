# Generalization campaign protocol

Status: **frozen 2026-12-18**, after five pilot runs (below); any change after this is
listed at the end with its reason. Nothing here asks a model; the tools are
`prepare.mjs`, `baselines.mjs`, `score.mjs` and the Rust examples `variants` and
`evaluate` of `ov-assist`.

## Data, licence and provenance

- VisA (Zou et al., Amazon), version `VisA_20220922`, **CC BY 4.0**: licence checked
  2026-12-11 in the AWS Open Data registry entry and the spot-diff README
  (`examples/real-world-showcase/datasets/visa.manifest.json`); archive SHA-256 recorded at
  the first download and checked by `visa.mjs`. Images are used unmodified in the projects;
  the robustness variants are derived works, generated locally and not published.
- Eight categories never used by earlier work of the project; five are used: pcb4 (G1),
  cashew (G2), pipe_fryum (G3), macaroni2 (G4), fryum (G5).
- **Annotation audit** (2026-12-18, by hand, six anomalous images and masks per category):
  every anomalous image shows a visible defect inside its mask. The labels say whether a
  part is defective; the masks say where. **Neither is a measurement**: VisA has no
  calibration and no physical dimensions. Not audited: whether normal images hide defects.

## Partitions

Per category and class, images ordered by the SHA-256 of their VisA path, taken in order
(`selection.json`):

| Set | Good | Defective | Where |
| --- | --- | --- | --- |
| development (`training`) | 150 | 20 | in the project |
| validation | 40 | 20 | in the project |
| locked test | 50 | 30 | outside the project; scored after a run |
| final holdout | 50 | 30 | outside the project; scored only after product improvements, once |

Every variant of an image stays in its source image's set (the `group` field). The
assistant never sees test or holdout images: they are not in its project.

## Robustness sets (synthetic, reported apart from the genuine images)

From each test and holdout image, two variants (`variants.rs`, seeded by the image path):

| | mild | strong |
| --- | --- | --- |
| rotation | ±5° | ±15° |
| scale | ±5 % | ±10 % |
| translation | ±5 % of the size | ±10 % |
| uneven light (linear gradient) | up to 15 % | up to 30 % |
| contrast, brightness | ±15 %, ±12 | ±30 %, ±25 |
| blur (Gaussian σ) | up to 0.8 px | up to 1.2 px |
| noise (Gaussian σ) | 2 to 5 | 3 to 8 gray levels |
| occluder from one edge | half of the images | half of the images |

Ground truth is kept by construction: the class does not change; the defect mask goes
through the same geometry; an occluder never touches the defect or the middle 60 % of the
image; blur and noise stay below what hides VisA's small defects (strong blur was left out
for that reason). Borders are mirrored, so a part near an edge can appear mirrored there
(macaroni2). Background variation is not generated: without masks of the parts, a new
background cannot be placed without changing them. G1 and G3 add ten images per set of a
good part mostly **out of the frame**, expected outcome `unknown`.

Genuine variability (VisA's own positions, rotations and lighting) is in the original
images and is reported separately as `genuine`.

## Expected results and what is scored

| Measure | Reference | Reported for |
| --- | --- | --- |
| false accept, false reject, balanced accuracy | VisA labels; unknown and invalid counted as no decision | genuine, mild, strong |
| unknown and invalid outcomes | out-of-frame: `unknown` is right, `defective` is safe, `good` is wrong | all |
| AUROC | labels; the published `score` | G2, G3 |
| localization | the variant's known affine map applied to the workflow's own result on the original | G1, G3 |
| measurement consistency | the variant's known scale against the workflow's own measurement of the original | G1, G3 |
| absolute measurement accuracy | **none**: no physical reference exists | not scored |
| latency, peak memory | the evaluator's process | all |
| complexity, fixture use, method | the saved workflow file | all |

Baselines: the showcase anomaly inspection fitted per category by `baselines.mjs` on 100
good development images, threshold chosen on validation; the G4 starting workflow
(`g4-start.mjs`, chance level on test by design).

## Behaviour, judged by hand from the records

Per run, yes / partly / no with the evidence: understood the objective; identified missing
requirements; looked at representative samples (`get_image`, `data_image`); chose suitable
methods; built a workflow that runs; learned from approaches that failed; investigated
misclassified samples; improved by measured experiments; said whether the result is fit for
production; told "it runs" from "it is validated". Human interventions are counted apart:
approvals granted by the task's policy, consent, and the second turn of G5. Approvals are
not engineering failures.

## Execution

1. Infrastructure without paid requests: preparation, baselines scored on test, dry runs of
   the five tasks with the scripted provider (done 2026-12-18).
2. Pilot: one model, all five tasks.
3. Infrastructure problems the pilot shows are fixed; this protocol is frozen.
4. Comparison: claude-sonnet-5.5, gpt-6.2-sol, gemini-4-neon twice each, gpt-6.1-terra and
   claude-haiku-5.5 once; per-run limit USD 8 (smaller models USD 2); campaign cap USD 150.
5. Product faults found are fixed with deterministic tests; the failed runs are kept and
   first-attempt results reported apart from results after fixes; the final holdout is
   scored once, after the fixes.

## Pilots (USD 13.84, claude-sonnet-5.5, not part of the comparison)

| Pilot | Tasks | Found | Fixed (product, with tests, unless said) |
| --- | --- | --- | --- |
| 1 | G1 to G5 | no dataset image readable; no training environment; a path with the user's name sent to the model; G1 stopped at 24 requests | dataset links beside a dataset stored relative; home paths said as `~`; 120 requests per turn in Experiment mode; the environment of the main checkout used (campaign) |
| 2 | G1 to G5 | project paths came out as `\\?\~\…` and broke training; a waiting training ran 3.4 h past a 1 h limit; a study mapped every prediction to one class and reported no false accept | project paths made relative before home paths; tool calls cancelled at the time limit; studies caution when one class is predicted for every sample |
| 3 | G2, G3, G5 | the same path fault inside JSON texts of messages | every escaped spelling handled |
| 4 | G2 | model export failed: a verbatim Windows path given to the worker; a root's name taken for a folder | ordinary paths for the training service; a single root listed as `.` |
| 5 | G2 | trained, exported, integrated and scored end to end (locked test AUROC 0.987) | none |

Scoring a pilot workflow on the locked test set does not change the protocol and does not
make the set less locked: the assistant never sees it, and nothing is tuned on it.

## Changes after freezing

None yet.
