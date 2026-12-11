# Independent verification of 75daafe (D1: blobs of one or two pixels)

The showcase agent's independent check of the M6.5 fix commit `75daafe`
(branch `claude/m6.5-deep-learning-inference`). The showcase baseline is
`dbd3060`. Its original results in [../../results](../../results) are not
changed: everything here was measured again, side by side.

Builds: release, `ov-cli` and `ov-mcp` with OpenCV and ONNX Runtime 1.32.0
(CPU), Windows 11. `75daafe` was built in a separate detached worktree; the
M6.5 checkout and branch were not touched.

## D1: tiny components

| Check | dbd3060 | 75daafe |
| --- | --- | --- |
| [repro/blobs-tiny-component](../../repro/blobs-tiny-component) (10 cases: 1 px, 2 px horizontal, vertical and diagonal, 3 px line, border and corner contact, several tiny components, part with noise, `min_area` 2 and 3) | 2 of 10 | **10 of 10** |
| [repro/blobs-placed-mask](../../repro/blobs-placed-mask) (hybrid with the 55 × 55 anomaly mask labelled directly, no resize) | 1 of 2 | **2 of 2** |
| Direct labelling on boards 039, 010, 050, 0617 / 000, 0083 | 4 failed with "at least three vertices (there are 2)" / 2 completed | all 6 completed |
| Showcase suites (hybrid, pcb, capsules, surface, identification) | 15 of 15 | **15 of 15** |
| Hybrid held-out evaluation, 100 images ([hybrid-pcb1-evaluation.json](hybrid-pcb1-evaluation.json)) | AUROC 0.914, F1 0.873, Dice 0.583, 0 invalid | identical; 0 of 100 per-sample differences |

Measurements of the tiny components (`75daafe`):

| Component | pixel_count | area | centroid | bounds | outline |
| --- | --- | --- | --- | --- | --- |
| 1 px at (2, 1) | 1 | 1 | (2.5, 1.5) | 1 × 1 | cell square (2,1)–(3,2) |
| 2 px horizontal | 2 | 2 | (2, 1.5) | 2 × 1 | 2 × 1 cell rectangle |
| 2 px vertical | 2 | 2 | (2.5, 2) | 1 × 2 | 1 × 2 cell rectangle |
| 2 px diagonal, at the corner | 2 | 2 | (5, 4) | 2 × 2 | two cell squares joined at (5, 4); `touches_border` true |
| 3 px line | 3 | 3 | (2.5, 1.5) | 3 × 1 | **(1.5,1.5) (2.5,1.5) (3.5,1.5) (2.5,1.5)**: through pixel centres, zero area, a repeated vertex |

On the placed mask of board 039 the regions measure 4866 and 423 px² in
the board frame (4882 and 426 px² with the resize workaround), and the
centroids agree within 0.6 px.

Remaining observations, sent to the M6.5 owner:

1. **Thin lines keep a degenerate outline.** A component of three or more
   collinear pixels still gets an outline through the pixel centres
   (zero area, revisiting a vertex). It passes the three-vertex rule but is
   not a simple polygon, unlike the new cell outlines of one- and two-pixel
   components. The directive names thin lines and degenerate contours
   explicitly.
2. **`pixel_count` counts mask cells, `area` is in the measured frame.** On
   the placed mask the largest region is 23 cells and 4866 px². This is
   correct, but it changes the meaning of any rule written on `pixel_count`.
   The showcase writes its rules on `pixel_count` because expressions cannot
   read a quantity's value (G6). It therefore keeps its resize step until
   rules can compare `area`.
3. The diagonal pair's outline touches itself at one vertex (a pinched
   polygon). Acceptable if documented.

## Item 10: model reopening

[model-open.json](model-open.json), from
`scripts/compare-model-open.mjs`: `ov bench` (10 iterations after 2
warm-up runs) of the AI-only and hybrid workflows on board 039. The two
builds alternated for three rounds.

| | ai.model.open per run, dbd3060 | ai.model.open per run, 75daafe |
| --- | --- | --- |
| AI only | 37.1, 38.7, 59.1 ms | 0.55, 1.05, 1.08 ms |
| Hybrid | 36.4, 41.0, 41.7 ms | 0.59, 1.82, 0.58 ms |

The opened-model cache removes the per-run reopen inside one process. The
showcase's original 21–23 ms were measured on an idle machine. During this
verification another session was compiling, which made all timings 1.5–3×
slower and noisy. Whole-run times are therefore not compared here
([benchmarks.json](benchmarks.json) and the control run
[../dbd3060-control/benchmarks.json](../dbd3060-control/benchmarks.json)
show the load). They will be re-measured on an idle machine.

## Correction to an earlier statement

When first reporting D1 on real data I listed the good board 0083 among
the failures. That run used an image path that did not resolve. 0083 has
an empty mask and completes with either build.
