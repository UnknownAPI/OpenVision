# Platform assessment

An application engineer's assessment of OpenVision after building the
showcase on real VisA images, at baseline `dbd3060` (branch
`claude/m6.5-deep-learning-inference`). The engine was not changed. Every
finding below was met while building or running a showcase workflow. Where
it is a defect, a minimal reproduction is given. Severity is the impact on
someone building an inspection: **high** (wrong or failed results without
a reasonable workaround), **medium** (a workaround exists but costs time
or clarity), **low** (cosmetic or minor).

## What works well

- **A real hybrid application can be built from the existing nodes.** The
  showcase combines a persistent shape pattern, alignment, frozen-CNN
  features, tensor statistics, anomaly decoding, blob measurement and
  explicit rules. On the same held-out images it beats both the AI-only and
  the classical workflow (AUROC 0.914 against 0.847). The engine did not
  need a change.
- **Validation messages are specific and actionable.** An unknown structure
  field gets a message that lists the existing fields. A wrong port in an
  MCP transaction names the operation index and the reason. A forgotten
  revision guard says how to read the revision. An expression checked with
  `check_expression` names the unknown node with its column range. See
  [mcp-session.md](mcp-session.md).
- **Invalid and rejected stay distinct everywhere.** A missing image is a
  failed run with invalid outputs, a board that cannot be localised is a
  valid `unknown`, and `ov test` checks both kinds of case.
- **Frames carry through.** Blob coordinates measured on a half-resolution
  image come back in the source image's frame. The aligned board is shown
  in the board frame, and its heat map lands on it.
- **The CLI's `--json` contract is consistent.** Every showcase script
  drives `ov run`, `ov bench`, `ov batch`, `ov resource create/export` and
  `ov test` through it without scraping text.
- **The desktop editor opens generated workflows like hand-made ones.**
  Groups, notes, subgraphs, the dataset tab and the overlays work on files
  written by a script. A real run of the hybrid workflow completes in the
  app in about 2.4 s (debug build).

## Defects

### D1 — `std.segment.blobs` fails on a component of one or two pixels (high)

A label image whose components include a single pixel or two adjacent
pixels makes the node fail, and the whole run becomes invalid:

```
node type `std.segment.blobs` set output `blobs` to a malformed value:
element 0: field `outline`: `std.polygon` requires: There are at least three vertices. (there are 2 vertices)
```

Reproduction: [repro/blobs-tiny-component](repro/blobs-tiny-component),
a 6 × 5 PGM with one or two set pixels → `std.segment.label` →
`std.segment.blobs` with default inputs. `ov test
reports/repro/blobs-tiny-component/repro.ovtest.json` passes the case of
three pixels in a row and fails the three `BUG D1` cases, which state the
expected behaviour. Setting
`min_area` avoids the failure only when the image is unscaled. On an image
placed in a larger frame (an anomaly map of 55 × 55 cells placed over the
source image) every pixel has a large area, so `min_area` does not remove
these components and the run fails. The showcase works around it by
labelling the mask after resizing it to the source resolution
(`scripts/library.mjs` `measureRegions`). Expected behaviour: a blob of
fewer than three outline vertices gets a degenerate outline (or none),
never a failed node. Noise pixels are normal in real masks.

### D2 — Diagnostic plots of nodes inside subgraphs are not reachable over MCP (medium)

`run_workflow` lists plots under `spatial.plots` only for top-level nodes.
In [results/mcp-plot-probe.json](results/mcp-plot-probe.json) the same
`std.find.circle` is listed at the top level and not inside a `call`.
Every measurement of the classical PCB workflow runs inside subgraphs
(`inspect_board`, `inspect_hole`), so its caliper profiles cannot be read
by an agent. Reproduction: `node scripts/plot-probe.mjs`.

### D3 — Images inside optional outputs are not listed by `run_workflow` (medium)

The PCB workflow's `difference` output (`core.optional<core.image>`) has
no image handle in the `images` list of `run_workflow`, so `get_image`
cannot show it (observed with `scripts/mcp-preview.mjs`). An agent can
look at the image only if the workflow publishes it unwrapped.

### D4 — A circle finder returns an implausible circle instead of failing (medium)

On one good board (`pcb1/normal/0617`) the transducer spacing measures
11 991 px instead of about 560 px: `std.find.circle` fitted a circle whose
centre lies far outside its search ring, and reported it as found
([results/pcb-measurement-spread.json](results/pcb-measurement-spread.json)).
A fit should be checked against its search region: a centre outside the
region, or a radius far from the expected one, should be `not found` or
carry a status. Until then a workflow needs its own plausibility rule.

### D5 — Status bar prints "frame boardat (−500, −380)" (low)

In the image viewer's status line a space is missing between the frame
name and "at" when the image has an origin (visible in
[media/hybrid-anomaly-aligned-heatmap-viewer.png](media/hybrid-anomaly-aligned-heatmap-viewer.png)).

### D6 — `ov batch` / `run_batch` report no agreement in outcome mode (low, possibly by design)

With `--outcome`, the summary counts outcomes but reports
`accepted 0, rejected 0` and an empty `confusion` and `agreement`, even
though the dataset's outcomes declare `acceptance` and every sample has
an expected label
([results/batch-hybrid-pcb1-quick.json](results/batch-hybrid-pcb1-quick.json)).
The showcase computes these metrics itself (`scripts/evaluate.mjs`). If
this is intentional (agreement only with a verdict), the help text should
say so.

## Missing capabilities met by the showcase

| # | Gap | Effect | Workaround used |
| --- | --- | --- | --- |
| G1 | No node gives an image's width and height | Resizing a mask back to its source size needs the size | `std.tensor.from_image` → `std.tensor.shape` (`library.mjs imageSize`) |
| G2 | No conversion of gray32f to gray8, and the 8-bit thresholds (`std.image.threshold`, Otsu) refuse gray32f | HSV channels, colour distances and anomaly maps cannot be thresholded automatically | `opencv.core.in_range` with fixed limits; resize the decoded gray8 mask instead |
| G3 | Subgraphs cannot read workflow variables | `inspect_aligned` takes 11 pass-through inputs | Pass everything as inputs |
| G4 | A connection does not widen `T` to `optional<T>` | Binding an optional port needs an expression | `{"expression": "$node.port"}` |
| G5 | Generic nodes producing empty lists need explicit type arguments | Builder must know the element type | `type_args` |
| G6 | Expressions have no `count`, `filter`, comprehension or string `replace`; lists cannot be concatenated with `+`; quantities have no `.value` | Counting per-capsule statuses, normalising OCR readings (O/0) | Per-item 0/1 outputs and `sum`; `std.list.concat` nodes; `pixel_count` instead of `area` |
| G7 | No function library across workflow files | Shared functions are duplicated in every file | `scripts/library.mjs` emits identical subgraphs |
| G8 | `ov batch` takes no input overrides | Tuned parameters cannot be passed to a batch | `ov run` per image (`scripts/evaluate.mjs`) |
| G9 | Workflows cannot declare structure types | Per-component results are parallel lists | Lists of scalars per field |
| G10 | No AI detector, segmenter or text detector for industrial parts among the pinned models; no training or fine-tuning | Demonstrations G/H (AI detection, AI segmentation) are limited to the anomaly mask; OCR needs a fixed region | Anomaly mask as a learned segmentation; fixture-relative text region |
| G11 | Model resources are reopened on every run, also in `ov bench` (≈ 21–23 ms each) | Warm throughput | — |
| G12 | `save_workflow` refuses a path whose folder does not exist | Agents must create folders out of band | `mkdir` before saving |
| G13 | No maximised or detached image viewer in the desktop app | Overlays are small at 1440 × 880 | Screenshots crop the viewer with the DevTools protocol |

## Usability findings

- **Pattern localisation on real boards scores low but separates well.**
  Correct matches score 0.35–0.56 and absent boards lower. A default
  minimum score of 0.5 would have rejected most boards. The ±180° search
  takes 230 ms at half resolution, which is about half of the hybrid's
  time.
- **Tuning on 20 images does not hold on held-out images.** The PCB
  classical workflow reaches a balanced accuracy of 0.80 when tuned and
  0.67 held out; the capsules workflow 0.75 and 0.59. OpenVision has no
  tool that warns about small tuning sets or estimates the variance of a
  threshold. The showcase reports both numbers.
- **Dataset labels can be confounded with acquisition.** PCB1 orientation
  predicts the label (balanced accuracy 0.85 with no defect evidence). A
  dataset-audit step (distribution of poses, sizes and intensities per
  label) would be a valuable product feature for anyone evaluating models.
- **Classical segmentation of translucent touching parts is hard.**
  Capsules cast coloured halos. The per-capsule reasons make the failure
  visible ("fragment", "dented outline"), which is the right behaviour.
  The tools, however, cannot fix the lighting.
- **OCR confuses O and 0** in the board font: 37 of 89 boards read
  "HC-SRO4". Industrial OCR verification usually normalises such
  confusable characters before comparing. With G6 this cannot be done in
  an expression.
- **Overlay labels repeat on every item.** With 19 capsules the labels
  ("capsule", "oriented bounds") cover the image
  ([media/capsules-overlays-viewer.png](media/capsules-overlays-viewer.png)).
  A per-layer label switch would help.
- **The desktop status line saved the layout ("Saved (layout changed)")**
  after only opening and running. The layout files were not modified on
  disk (checked with `git status`), so the message is misleading rather
  than harmful.

## Recommended product improvements (prioritised)

1. Fix D1 (blobs on tiny components). It makes any real mask a possible
   cause of an invalid run.
2. Expose nested diagnostics (plots, images in optional outputs) over MCP
   (D2, D3). Agents debug through these, and real workflows are nested.
3. Add image utilities: size (G1) and depth conversion with scaling to 8
   bits (G2), so that float maps can be thresholded by Otsu.
4. Make subgraphs able to read configuration variables, or add explicit
   capture (G3). Allow a function library shared across files (G7).
5. Add list and string functions to expressions: `count`, `filter`,
   `replace` and `upper` (G6).
6. Add fit plausibility to the find tools (D4): a centre within the region
   and a radius tolerance.
7. Let `ov batch` take `-i/-s` overrides and report agreement in outcome
   mode (G8, D6).
8. Cache opened model resources across runs of one process (G11).
9. Add a dataset audit (pose, size and intensity by label) and a warning
   for small tuning sets.
10. Allow structure types in workflows (G9) for per-component results.
