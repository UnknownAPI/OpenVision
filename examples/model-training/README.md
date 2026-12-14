# Training on real pictures

Scripts that prepare data, train, export, evaluate and choose with `ov train`,
as a person or a program would. Guide: [docs/training.md](../../docs/training.md).

| Script | Demonstration | Pictures |
| --- | --- | --- |
| `classification.mjs` | A: good and defective parts | VisA candle, pcb1 |
| `components.mjs` | B: components of a board the general detector does not know | pcb1 |
| `segmentation.mjs` | C: where the defect is, and its area by the classical tools | pcb1, candle |
| `instances.mjs` | D: every defect by itself | pcb1 |
| `anomaly.mjs` | E: what is normal, learned from 100 good parts in four ways | pcb1 and others |
| `text.mjs` | F: a reader adapted to printed codes | drawn codes, markings of pcb1 |
| `active.mjs` | G: which 40 pictures are worth a label | candle |
| `hybrid.mjs`, `orientation.mjs` | H: classical, trained, and both together | pcb1 |
| `benchmark.mjs` | How long the steps take | those of A, B, C, E |

## Running

The pictures are those of the showcase: fetch them and make its resources as
[its README](../real-world-showcase/README.md#reproducing) says. Known networks
are fetched by `fixtures/pretrained/fetch.mjs`, which names source, size and
licence. Then, from the repository root:

```sh
. native/opencv/env.sh && . native/onnxruntime/env.sh
cargo build --release -p ov-cli --features opencv,onnx
target/release/ov train setup openvision.torch --yes      # says first what it fetches
node examples/model-training/classification.mjs candle    # OV=<path of ov> if it is elsewhere
```

`KEEP=1` uses what is trained already. Datasets, experiments and models go to
`cache/`, which Git ignores; `results/` holds what the scripts found.

## How to read the numbers

- Everything ran on one laptop processor (Intel Core Ultra 7 356H). **No
  graphics card took part**, and several trainings ran side by side: times say
  how long it took then, not how fast it is.
- The test pictures are the 50 good and 50 defective ones the showcase held
  out. They are locked: no worker got them, and no threshold was chosen with
  them. They have been looked at in earlier milestones, so the differences
  between our own approaches are fairer than any single number.
  [What the locked pictures were used for](#what-the-locked-pictures-were-used-for)
  says where that went further than it should have.
- 100 pictures are few: one more mistake is 2 points of a rate.
- The pictures are VisA's (CC BY 4.0). They show what this data shows; no
  production line was inspected, and nothing was measured in millimetres.

## A. Good or defective

40 defective and 240 good candles to learn from, 70 to validate with.

| Network | Right, mean of both classes | Defective accepted | Good rejected | Training | File |
| --- | --- | --- | --- | --- | --- |
| Small residual network, random weights | 0.96 | 2 of 50 | 2 of 50 | 2 min | 1.2 MB |
| The same, pictures varied | 0.73 | 5 of 50 | 22 of 50 | 13 min | 1.2 MB |
| From SqueezeNet (ImageNet) | 0.84 | 15 of 50 | 1 of 50 | 5 min | 2.9 MB |
| The first one as INT8 | 0.94 | 2 of 50 | 4 of 50 | | 0.34 MB |

The same studies with changed pictures (share of both classes recognised; 0.5 is
guessing):

| Condition | Random weights | Pictures varied | From SqueezeNet |
| --- | --- | --- | --- |
| as taken | 0.96 | 0.73 | 0.84 |
| turned by 10° | 0.85 | 0.73 | 0.50 |
| turned by 180° | 0.50 | 0.72 | 0.43 |
| moved by 60 px | 0.81 | 0.66 | 0.50 |
| smaller, 0.8 | 0.74 | 0.68 | 0.50 |
| noise | 0.67 | 0.74 | 0.84 |
| blurred | 0.88 | 0.73 | 0.85 |
| darker | 0.50 | 0.53 | 0.82 |
| brighter | 0.50 | 0.74 | 0.80 |
| less contrast | 0.50 | 0.59 | 0.84 |
| 5 % covered | 0.85 | 0.76 | 0.84 |

One gray level is enough to spoil the first network, as found later:
[candles under other light](../optimization/README.md#candles-under-other-light).

**INT8.** ONNX Runtime 1.32 static quantisation in QDQ form; ranges from 100
training pictures (named in the results), none of another part. Convolutions and
matrix products only. Weights are signed integers of **7 bits** (−64 to 64), one
scale per channel; activations unsigned, 8 bits, one scale per tensor. On 8 pictures
to validate with, the scores differ by at most 0.13 where the largest is 2.8.
Verified here on the processor named above, and with drawn pictures in CI on x86
(Windows, Linux) and arm64 (macOS); other processors are not covered by that. **It
is not faster here**: the model alone takes 1.0 to 1.2 ms as FP32 and 1.2 ms as
INT8 (three times 100 runs). What it saves is space. The first INT8 file had
weights of 8 bits and accepted 6 defective candles and rejected none. It no
longer exists: the script deleted it when it made the new one. Its numbers are in
the history of this repository (`3c1c609`).

The best network on the pictures as taken is worthless under another lamp.
Varied pictures make it steady and worse. None of the three is fit for a line
whose light changes; the table says so before anybody finds out there.

**On boards it learns the wrong thing.** The same three trainings on pcb1 reach
0.83, 0.83 and 0.87. With the pictures turned by 180° they reach 0.37, 0.30 and
0.19, far worse than guessing: they mostly learned which way the board lies,
which in this data goes together with the label
([what gives the label away](../dataset-validation/README.md#what-gives-the-label-away-b)).
0.87 is therefore no evidence that a defect is recognised. (One copy of
every picture, turned by up to 180°, was added to it in the second training, and
that did not cure it.)

## B. Components of a board

Nobody has drawn boxes of VisA's components. A classical workflow proposed
2170 on 160 good boards, **reviewed by nobody**; the detector learned from them
as weak labels.

- **Agreement** with that workflow on good boards it never saw: 317 of 329
  components, median distance 3.3 px. This compares two methods; it is no
  accuracy.
- **Ground truth**: VisA's people marked 9 components as missing. 8 were not
  reported, 1 was reported all the same. Of the other components on defective
  boards 421 were found and 82 were not. On 17 boards the classical workflow
  found no board to compare with.
- **As a fixture** for calipers on the rims of the two transducers: 47 of 50
  boards measured from the detector's positions, 46 from the pattern. The
  spacing is 560.5 ± 4.7 px against 560.2 ± 5.2 px, median difference of a
  board 1.1 px.

A detector that does not find every component that is there cannot say that one
is missing without being wrong often.

## C. Where the defect is

40 defective pictures with VisA's masks and 40 good ones to learn from.

| | pcb1 | candle |
| --- | --- | --- |
| Overlap with the drawn areas (Dice) | 0.81 | 0.48 |
| Defects seen | 78 % | 60 % |
| False areas per picture | 0.01 | 0.04 |
| Training | 30 min | 55 min |

The classical contour tools measured the areas (`measured` in the results). The
median area found is 1.9 times the drawn one on pcb1 and 2.7 times on candle:
the areas say where to look, not how large a defect is. Nothing was found on 7
and 13 of the 50 defective pictures.

## D. Every defect by itself

89 defects of two kinds to learn from are too few. With the score limit chosen
on the validation pictures the model finds **12 %** of the test defects, 83 % of
what it reports is right. With both kinds taken as one, and 36 instead of 24
epochs, it is 9 % and 44 %; the validation pictures chose the first, too. That the task itself works is tested with drawn parts
in `crates/ov-cli/tests/training.rs` (average precision of at least 0.9 at half
overlap); on this data segmentation (C) is the better choice.

## E and H. What is normal, and the whole inspection

100 good boards to learn from; the limit is the highest score of 10 good
validation pictures. Decisions at that limit, on all 100 test pictures:

| pcb1 | AUROC | Defective accepted | Good rejected | Without a decision |
| --- | --- | --- | --- | --- |
| Classical rules (showcase) | — | 28 of 50 | 2 of 50 | 15 |
| Fixed statistics of features (showcase) | 0.85 | 1 of 50 | 24 of 50 | 7 |
| Board aligned, then fixed statistics (showcase) | 0.91 | 1 of 50 | 7 of 50 | 19 |
| PatchCore, trained here | 0.92 | 13 of 50 | 2 of 50 | 0 |
| PaDiM | 0.86 | 12 of 50 | 9 of 50 | 0 |
| Student and teacher | 0.88 | 19 of 50 | 6 of 50 | 0 |
| Reconstruction | 0.79 | 23 of 50 | 7 of 50 | 0 |
| **Board aligned, then PaDiM** | **0.99** | **1 of 50** | **4 of 50** | **11** |

The last row is the hybrid: a classical workflow finds the board and turns it
the right way up, and a model trained on such boards judges it. PaDiM was
chosen with the validation pictures. 11 boards were not found, 8 of them
defective; they are invalid runs, never good ones. Its AUROC is that of the 89
boards that were found. "Without a decision" counts *unknown* and *manual
review* for the showcase, and invalid runs for the hybrid.

Everything the hybrid did with the 100 pictures:

| | Accepted | Rejected | Invalid: board not found | Unknown | Manual review |
| --- | --- | --- | --- | --- | --- |
| 50 good | 43 | 4 | 3 | 0 | 0 |
| 50 defective | 1 | 41 | 8 | 0 | 0 |

| | |
| --- | --- |
| Decided | 89 of 100 |
| Right, of those it decided | 84 of 89 (94.4 %) |
| **Right, of all** | **84 of 100** |
| Defective accepted | 1 of 50 (2 %); of those decided 1 of 42 (2.4 %) |
| Good rejected | 4 of 50 (8 %); of those decided 4 of 47 (8.5 %) |
| Defects found, of all | 41 of 50 (82 %) |
| Invalid runs | 11 of 100 |

"1 defective accepted" holds only if somebody looks at the 11 boards it did not
find. Eight of them are defective, so a board that is not found is a warning of
its own.

Where the defect is (average precision of the pixels, 1 is best): PatchCore
0.87, student and teacher 0.57, PaDiM 0.37 on the pictures as taken; 0.76 for
PaDiM and 0.77 for PatchCore on aligned boards.

**How large is it?** The classical contour tool measured what the hybrid marked
on the 42 defective boards it found (`hybrid.measured`). Something was marked on
every one of them, but the area is anything from 0.1 to 11 times the one VisA's
people drew, 1.4 times in the median. The region shows a person where to look;
it is no measurement of the defect.

**Other products**, the pictures as they were taken (AUROC; 0.5 is guessing):

| | candle | macaroni1 | capsules |
| --- | --- | --- | --- |
| Fixed statistics (showcase) | 0.88 | 0.73 | 0.55 |
| PatchCore | **0.91** | **0.87** | 0.70 |
| PaDiM | 0.88 | 0.77 | 0.57 |
| Student and teacher | 0.72 | 0.71 | 0.53 |
| Reconstruction | 0.59 | 0.68 | **0.72** |
| PatchCore: defective accepted, good rejected, of 50 | 16, 3 | 21, 4 | 38, 2 |

A limit from 10 good pictures lets many defects pass on all three. Capsules lie
anywhere in their picture; none of the methods is usable there as it is.

**Is it the defect?** In pcb1 nearly all defective boards lie upside down
([what gives the label away](../dataset-validation/README.md#what-gives-the-label-away-b)),
and light and shadow turn with the board. `orientation.mjs` compares only
boards that lay upside down, 11 good and 41 defective ones. The aligned PaDiM
still tells them apart with an AUROC of 0.97, PatchCore with 0.96, so most of it
is the defect. Good boards that lay upside down do get somewhat higher scores
(0.70 and 0.61; 0.5 would be none). For the student and teacher it is 0.76, and
only 0.70 is left for the defect: that model follows the orientation. 11 good
boards are too few for more than that.

## F. A reader for printed codes

PP-OCRv5 was trained further with 2400 drawn codes in which O and 0 stand in
every place. Lines read exactly, nothing corrected afterwards:

| | Published | Trained further |
| --- | --- | --- |
| Markings of 89 boards | 0.97 (HC-SR04 read as HC-SRO4 three times) | 1.00 |
| 200 drawn codes it never saw | 0.82 | 0.985 |
| 60 ordinary lines of print | **0.67** | **0.32** |

It has forgotten: small letters turn into capitals, *e* into 0, full stops into
commas.
Use it for codes of this kind only, next to the published one. A reader from
random weights had learned nothing after the same 8 epochs (0.00). The marking
is the same text on every board, so 89 boards are one word read 89 times.

## G. Which pictures are worth a label

A classifier starts with 28 labelled candles. Twice 20 of a pool of 276 are
chosen, labelled and learned from. Every strategy has the same budget, the same
training and the same five starts. Right, mean of both classes, on the locked
pictures; mean and deviation of the five starts:

| Strategy | 28 labels | 48 | 68 | Better than random with 68 |
| --- | --- | --- | --- | --- |
| Random | 0.78 ± 0.10 | 0.76 ± 0.10 | 0.79 ± 0.05 | |
| Uncertainty | 0.78 ± 0.10 | 0.82 ± 0.06 | 0.83 ± 0.06 | 4 of 5 starts |
| Diversity | 0.78 ± 0.10 | 0.82 ± 0.01 | 0.80 ± 0.04 | 1 of 5, 1 equal |
| Combined | 0.78 ± 0.10 | 0.84 ± 0.03 | 0.87 ± 0.03 | 5 of 5, by 0.03 to 0.11 |

The combined strategy looks worth a try. It is not proven: five starts all
pointing the same way happen by chance in one of 16 cases, three strategies were
compared, and it is one product with one network. With 48 labels random was
better than it once. **The reviewer was simulated**: VisA's label was given for
every chosen picture. Nothing here says how much time a person saves.

## What the locked pictures were used for

No worker ever got a locked picture, no limit and no range was computed with
one, and where a script chooses between models it does so with the validation
pictures (hybrid, instances). But people and programs saw results on them while
the work went on, and that had consequences. The numbers on these 100 pictures
are therefore **evidence of development, not an independent test**:

- **Classical rules and the alignment of the board** come from the showcase, whose
  results on the same pictures were known. The hybrid is built on them.
- **Classification of candles.** A third training, from SqueezeNet with varied
  pictures, reached 0.50 on the locked pictures, which is guessing. It was
  replaced by *random weights, varied pictures* after that was seen; its numbers
  are in the history (`b6b08af`), not in the results. Which model became INT8 was changed at the same time,
  from that one to the best one (the best with the validation pictures, too).
- **Instances.** The second training (one kind, more epochs) was made because the
  first was poor on the locked pictures. The validation pictures chose between
  them, and chose the first.
- **Active learning.** The four strategies are compared on the locked pictures. To
  call one the best is a choice made with them.
- **INT8 with 7 bits** was decided by a wrong answer in CI on drawn pictures, not
  by these results. They were seen before and after.

The same training settings were kept for all products and methods of
[E](#e-and-h-what-is-normal-and-the-whole-inspection); nothing was tuned per
product. An independent number needs pictures nobody has looked at.

## How long it takes

`benchmark.mjs`, 2026-12-13, on the processor of a notebook (Intel Core Ultra 7
356H, 3 threads for the training, 31 GB; no graphics card that could train),
nothing else of ours running. Short trainings, measured once; inspections are
the median of 30 after 5. Seconds unless said otherwise.

| | Classifier | Segmenter | Detector | PatchCore |
| --- | --- | --- | --- | --- |
| Picture | 320 × 256 | 512 × 384 | 512 × 384 | 384 × 288 |
| Pictures to learn from | 280 | 80 | 160 | 100 |
| Start and preparation | 7.2 | 12.8 | 6.0 | 4.8 |
| One epoch | 7.1 | 15.3 | 19.6 | none: prepared once |
| One step of 8 pictures | 0.20 | 1.53 | 0.98 | |
| Writing a checkpoint | 0.04 | 0.04 | 0.03 | 0.03 |
| Whole short training | 36.7 (3 epochs) | 48.8 (2) | 46.4 (2) | 20.6 |
| Export and proof | 6.5 | 4.7 | 4.8 | 6.5 |
| Model; FP16; INT8 (MB) | 1.22; 0.61; 0.34 | 1.36; 0.69; 0.40 | 1.49; 0.76; 0.45 | 2.93; refused; refused |
| Most memory of the worker (MB) | 494 | 922 | 1233 | 1025 |
| Inspection, warm (ms) | 19.1 | 32.1 | 40.2 | 37.3 |
| of it the model (ms) | 0.8 | 3.5 | 12.2 | 15.1 |

Finding out what the worker has here takes 1.5 s. The rest of a warm inspection
is mostly reading the picture from its file and making it fit. The share of a
very small model scatters: a second measurement gave 4.1 instead of 0.8 ms for
the classifier.

Whole inspections of one board, from its file to the decision (demonstration H):

| Inspection | Warm (ms) | First one, program included (s) | Most memory (MB) |
| --- | --- | --- | --- |
| Classical | 288 | 0.33 | 48 |
| Model with fixed statistics | 189 | 0.37 | 173 |
| Hybrid with fixed statistics | 453 | 0.52 | 178 |
| PatchCore on the board as taken | 46 | 0.22 | 121 |
| Trained, aligned and hybrid | 375 | 1.67 | 747 |

Training on a graphics card was not measured: there is none here.
