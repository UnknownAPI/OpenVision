# Hybrid AI and classical inspection (M6.5-L)

Two demonstrations where a model and classical tools each do what they
are good at. The models are **constructed, not trained**: small ONNX graphs
written by `ov_onnx::fixtures` (`cargo run -p ov-onnx --example
make_fixtures`), in `../onnx-inference/`. They show the contracts working
end to end with real ONNX Runtime outputs; they say nothing about the
quality of a trained network. The images are synthetic
(`node generate.mjs`), and their ground truth is written in
`generate.mjs`, never taken from the implementation.

## A — AI localisation and precision measurement

`ai_localized_measurement.ovflow.json` (needs `--features onnx`):

1. **Localise** (model). The image is letterboxed to 64 × 64, made a
   tensor and run through `window_detector.onnx` (scores of 16 × 16
   windows at stride 8 are their mean intensities). `ai.detect` keeps the
   windows over the threshold, suppresses overlaps and maps them back to
   the image frame. Each detection is only a coarse place: its centre lies
   on a 32 px grid of the source image.
2. **Measure** (classical, one reusable subgraph per detection,
   `measure_part`). A region of the nominal plate size centred on the
   detection, **not turned**: a box is not an orientation. Find Rectangle
   fits each side within ±36 px, a second Find Rectangle in the rectangle
   found (±8 px) gives centre, length, width and angle; a fixture from
   that pose places the expected hole, which Find Circle measures.
3. **Decide.** Per plate: `not_found` when the coarse search finds no
   rectangle; `bad` when it finds one but the precise fit is rejected by
   the find tool's plausibility checks (a part that is there but not of
   the expected geometry, like the plate on its side: the rejected fit is
   never published as a measurement), or when length, width (±1.5 px), hole radius or hole position (≤ 1.5 px
   from the centre) are wrong, `good` otherwise. The carrier is `bad`
   when a plate is bad or not found or the count is not four.

| Image | Content | Carrier |
| --- | --- | --- |
| `nominal.pgm` | four plates, turned 0°, 8°, −12°, 4° | good |
| `defects.pgm` | too long (84 px), no hole, hole 6 px off centre, good | bad |
| `missing.pgm` | three plates | bad |
| `turned.pgm` | one plate on its side (90°): found, wrong geometry | bad |
| `empty.pgm` | no plate: the detector finds nothing | bad |

`crates/ov-cli/tests/hybrid.rs` checks every plate against the generator:
detection within 16 px per axis, measured centre and size within 0.05 px,
angle within 0.05°, centred holes within 0.05 px (the hole 6 px off
centre within 0.5 px; it is measured 0.25 px from its true centre). It
also runs the dataset `carriers.ovdata.json` as one batch (a missing image
is an invalid run).

```sh
. native/onnxruntime/env.sh
cargo run -p ov-cli --features onnx -- test examples/hybrid-ai/ai_localized_measurement.ovtest.json
cargo run -p ov-cli --features onnx -- batch examples/hybrid-ai/ai_localized_measurement.ovflow.json \
    examples/hybrid-ai/carriers.ovdata.json --input image_path --outcome part_outcome
```

## B — AI segmentation, OpenCV contours and blob measurement

`segment_and_measure.ovflow.json` (needs `--features opencv,onnx`):

1. **Segment** (model). `brightness_segmenter.onnx` gives class logits
   per 2 × 2 cell; `ai.segment.semantic` (bright class) makes the plate
   mask, placed over the image (frame units are pixels; one mask pixel is
   one cell).
2. **Regions** (M6 tools on the AI mask, no conversion node).
   `std.segment.label` and `std.segment.blobs`; one subgraph per region
   calls it a plate (≥ 200 pixels) and checks its size (40 × 24 px ± 2).
3. **Defects** (OpenCV on the same mask). `opencv.imgproc.find_contours`
   with the hierarchy; one subgraph per contour keeps holes of at least
   12 px² as defects.
4. **Decide.** `bad` for a missing, extra or wrongly sized plate or a
   defect, `unknown` when only a small unexpected bright region is seen,
   `good` otherwise.

The defect areas are worked out by hand: a hole of k × k cells has a
contour through the centres of the cells around it, an area of
4 · ((k + 1)² − 2) px² (56 for a 6 × 6 px defect, 92 for 8 × 8, 8 for a
2 × 2 px speck, which stays under the minimum).

| Image | Outcome |
| --- | --- |
| `seg_good.pgm` | good |
| `seg_defect.pgm` (one 6 × 6 px defect) | bad |
| `seg_defects.pgm` (three defects) | bad |
| `seg_speck.pgm` (a 2 × 2 px speck) | good |
| `seg_debris.pgm` (a small bright region) | unknown |
| `seg_touching.pgm` (two plates touching) | bad |
| `seg_missing.pgm` | bad |

```sh
. native/opencv/env.sh && . native/onnxruntime/env.sh
cargo run -p ov-cli --features opencv,onnx -- test examples/hybrid-ai/segment_and_measure.ovtest.json
```

Without OpenCV the workflow opens, reports `capability-unavailable` for
the contour node and saves unchanged
(`crates/ov-session/tests/compatibility.rs`); without the ONNX Runtime
library the inference node fails with `backend-unavailable` and the run is
invalid.
