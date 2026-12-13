# Datasets, annotation and evaluation on real pictures

Scripts that use `ov data` and `ov eval` as a person or a program would.
Guides: [dataset-studio.md](../../docs/dataset-studio.md),
[evaluation.md](../../docs/evaluation.md).

| Script | Demonstration | Pictures |
| --- | --- | --- |
| `annotation.mjs` | A: import, mark by hand and by two workflows, review, check, divide, freeze. F: training data for three tasks, read back | 41 of VisA Capsules |
| `pcb.mjs` | B: what gives the label away without a defect. C: three inspections on the same version | 220 of VisA PCB1 |
| `explore.mjs` | Alike, unusual and diverse pictures by image values and by features of a network | 120 of PCB1 |
| `measurement.mjs` | D: a measurement system, against known variances and on simulated pictures | 90 simulated |
| `robustness.mjs` | E: two inspections under 19 conditions | 40 of PCB1 |
| `physical-study.mjs` | Writes the empty tables for studies on real parts | none |

## Running

The pictures are those of the showcase: fetch them and make its resources as
[its README](../real-world-showcase/README.md#reproducing) says. Then, from
the repository root:

```sh
. native/opencv/env.sh && . native/onnxruntime/env.sh
cargo build --release -p ov-cli --features opencv,onnx
node examples/dataset-validation/scripts/pcb.mjs        # OV=<path of ov> if it is elsewhere
node examples/dataset-validation/scripts/explore.mjs
node examples/dataset-validation/scripts/robustness.mjs
node examples/dataset-validation/scripts/annotation.mjs
node examples/dataset-validation/scripts/measurement.mjs
```

Datasets go to `work/`, which Git ignores; open them in the desktop under
**Datasets**. `results/` holds what the scripts found. `workflows/` is
written by `derive-workflows.mjs` from the showcase's inspections: the same
decisions and thresholds, with the picture as input. The showcase's own files
and results are read, never changed.

## What gives the label away (B)

In PCB1 how the board lies tells *good* from *defective* with a balanced
accuracy of **0.85** [0.78, 0.92]: 49 of 50 defective boards lie upside down
or are not found, 36 of 50 good ones upright. The share of black pixels does
as well (0.86), and that has nothing to do with a defect either. The analysis
lists both without having been told where to look; it cannot say what causes
what.

## Three inspections (C)

50 good and 50 defective held-out boards, 95 % intervals:

| Inspection | Boards recognised, mean of both classes | Defective accepted | Good rejected | AUROC |
| --- | --- | --- | --- | --- |
| Orientation only | 0.85 [0.78, 0.92] | 1 of 50 | 14 of 50 | — |
| Classical | 0.57 [0.49, 0.65] | 25 of 50 | 3 of 50 | — |
| Learned features | 0.68 [0.61, 0.75] | 1 of 50 | 24 of 50 | 0.85 [0.76, 0.92] |
| Aligned, then learned | 0.73 [0.64, 0.81] | 1 of 50 | 7 of 50 | 0.91 [0.84, 0.97] |

The first column is a balanced accuracy over **all** boards: one without a
decision is not recognised. That is why it cannot be computed from the two
columns after it. What became of every board:

| Inspection | Good: accepted / rejected / review / unknown | Defective: accepted / rejected / review / unknown | Decided |
| --- | --- | --- | ---: |
| Orientation only | 36 / 14 / 0 / 0 | 1 / 49 / 0 / 0 | 100 |
| Classical | 44 / 3 / 0 / 3 | 25 / 13 / 4 / 8 | 85 |
| Learned features | 19 / 24 / 7 / 0 | 1 / 49 / 0 / 0 | 93 |
| Aligned, then learned | 33 / 7 / 7 / 3 | 1 / 40 / 1 / 8 | 81 |

No run was invalid, none is missing. Only *good* accepts and only *defective*
rejects; *manual review* and *unknown* (the board was not found) are neither
and were never counted as one of them.

| Inspection | Balanced accuracy of all 100 | Of the decided | Defective accepted, of the decided | Good rejected, of the decided |
| --- | ---: | ---: | ---: | ---: |
| Orientation only | 0.850 | 0.850 | 1 of 50 | 14 of 50 |
| Classical | 0.570 | 0.639 | 25 of 38 | 3 of 47 |
| Learned features | 0.680 | 0.711 | 1 of 50 | 24 of 43 |
| Aligned, then learned | 0.730 | 0.900 | 1 of 41 | 7 of 40 |

The last line is no success story: 19 boards have no answer, and 8 of the 11
the workflow did not find are defective.
`scripts/pcb-outcomes.mjs` counts all of this again without OpenVision, from
the stored outcomes and VisA's own table, and compares it with the studies
([`results/pcb-outcomes.json`](results/pcb-outcomes.json)). It found no error
in the formulas; the column was called *Balanced accuracy* and did not say over
which boards. `results/pcb.json` is unchanged.

- **No inspection beats the rule that looks at no defect.** The learned one
  accepts few defective boards partly because it rejects boards lying upside
  down, where nearly all defective ones are.
- Aligning first rejects fewer good boards (shown: 34 points, interval 20 to
  49) and marks defects better. The higher AUROC is **not shown** to be more
  than luck with 100 pictures.
- With 1 accepted of 50 the share may be as high as 10 %; the gate "at most
  5 %, with its interval" says *insufficient evidence*.
- The classical numbers differ from the showcase's published ones on four
  boards: the find tools reject implausible fits since `f31d8a4`. The others
  are the same. Dice is computed on the picture here and on the aligned board
  there.

## Pointing at things with a trained model

`scripts/interactive.mjs` uses MobileSAM as an assistant on VisA's pictures,
through `ov-mcp`, in one process
([`results/interactive.json`](results/interactive.json)). Nothing was tuned.

| What | Prompt | Result |
| --- | --- | --- |
| A candle that stands apart | a point | overlap 0.989 with the pixels brighter than 100 around it (geometry, no ground truth); the same from a point on the wick: 0.997 |
| One capsule of many, two that all but touch | a point each | one capsule each, the two share no pixel |
| The ring of a transducer | 2 points and one excluded in the middle | a ring with its hole |
| A board without one sensor | 2 points and one excluded | the area shrinks from 398 543 to 261 305 pixels |
| The same, refined from its own mask | one more excluded point | overlap 0.985 with the step before |
| A melted capsule | a box | overlap **0.963** with the mask of VisA's authors |
| Both sensors of a board | a box around both | overlap 0.60 with VisA's mask: it took the board between them as well. One box is the wrong prompt for two things |
| The shadow of a noodle | a point | **wrong**: it took the whole background |

The first answer after the start took 2.3 s (it reads the models), another
picture 0.7 s, every further prompt on a known picture 0.19 s (median of 20),
on the CPU. The server held 403 MB after one picture and 734 MB after six, of
which it keeps the last four. Going back and forth between pictures, and asking
about three at once, always gave the mask of the right one.

An agent's suggestion stayed a proposal; accepting it as the agent was refused
(`person-required`). The acceptance at the end was made by a script in a
person's place: the protocol was checked, **nobody judged these masks**.

## Conditions (E)

20 good and 20 defective of those boards. A selection; all 19 conditions are
in [`results/robustness.json`](results/robustness.json).

| Condition | Boards found (both) | Aligned, then learned: balanced accuracy | AUROC |
| --- | ---: | ---: | ---: |
| as it is | 36 | 0.75 | 0.98 |
| rotation 10 | 37 | 0.78 | 0.98 |
| rotation 45 | 39 | 0.47 | 0.28 |
| translation 160 | 36 | 0.75 | 0.98 |
| brightness -0.3 | 36 | 0.47 | 0.96 |
| brightness 0.3 | 35 | 0.42 | 0.97 |
| blur 2 | 40 | 0.95 | 1.00 |
| noise 0.1 | 37 | 0.70 | 0.98 |
| occlusion 0.05 | 31 | 0.28 | 0.74 |
| occlusion 0.15 | 0 | 0.00 | 0.50 |

Covering a twentieth of the picture is enough to lose boards; at 15 % none is
found by either, because both look for the same pattern first. Darker and
brighter pictures keep their order (AUROC 0.96 and 0.97) and lose the
threshold, which was chosen for another light.
Blurred pictures did better here: all 40 boards are found. That is something
to try on the development pictures, not a setting to take from held-out ones.
These 40 are the first by number and easier than the 100 above. These are
changed files, not a changed camera.

## From pictures to training data (A, F)

The same 41 capsule pictures go through everything: one copy is recognised at
import, shapes are drawn and corrected, a classical workflow proposes 861
capsules and a learned one 19 areas, a program that tries to accept them is
refused, 696 are accepted by stated criteria. The dataset is divided with a
locked test partition and frozen. Training data for classification (33
labels), detection (563 boxes) and semantic segmentation (16 masks) is read
back and counts the same.

**The reviewer is a script** that follows rules written in it. Its labels show
the way of working and are no ground truth; the good/defective labels and the
damage masks are VisA's.

## Measuring (D)

- 200 studies of 10 parts, 3 operators and 3 repeats with known variances: the
  analysis agrees with sums computed separately in the script within 1e-10,
  and the estimates scatter around the true variances.
- 90 simulated pictures of a hole: bias −3.8 µm, all 90 within twice the
  stated uncertainty, 2.9 % of the tolerance, no wrong decision.

**This says nothing about a real measurement system.** The studies on real
parts are still to be done: [`physical-studies`](physical-studies) has the
order of the readings and empty columns for a person, a part and a reference
instrument ([protocol](../../docs/physical-validation-protocol.md)).

```sh
ov eval measure --csv gauge.csv --quantity diameter --unit mm --analysis @gauge.analysis.json
```

## Attribution

VisA by Zou et al. (Amazon), CC BY 4.0
([registry](https://registry.opendata.aws/visa/),
[paper](https://arxiv.org/abs/2207.14315)). No picture of it is committed.
