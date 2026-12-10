# Pattern matching

Milestone 6-F. Decision: [ADR 0041](adr/0041-pattern-models.md).

1. **Prepare** with `std.pattern.train` (Rust):
   - Input: a gray8 image, an axis-aligned region (`std.rectangle` in the
     image's frame), an optional origin (default: the region's centre), an
     optional mask, a name, a frame name and a version.
   - Output: a `std.pattern_model` with:
     - the template and mask in the model frame, origin at (0, 0);
     - the origin, region and source of the training image;
     - a checksum.
   - Refusals: `pattern-too-small` (under 8 × 8), `pattern-without-contrast`,
     `roi-outside-image`, `frame-mismatch`.
2. **Match** with `opencv.imgproc.find_pattern` (OpenCV):
   - **Search:** TM_CCOEFF_NORMED with the model's mask, for every angle
     from Minimum to Maximum Angle by Angle Step and every scale from
     Minimum to Maximum Scale by Scale Step. At most Maximum Poses poses
     (`too-many-poses`); cancellation is checked per pose.
   - **Candidates:** up to Maximum Matches local maxima per pose, at least
     Minimum Score.
   - **Non-maximum suppression** across poses: best first, with candidates
     at least Minimum Distance pixels apart (default: half the template's
     smaller side).
   - **Pyramid (default):** with Pyramid Levels above 0 the search
     starts on an image reduced by `cv::pyrDown`. The automatic level
     count (−1) halves while the template's smaller side stays at least
     12 pixels, at most 4 times; 0 searches every pose over the full image.
     At the top level every pose is correlated, with angle and scale steps
     set by the template's reach there (1 pixel at its far corner) and
     never finer than the inputs'. Candidates scoring at least Minimum
     Score − 0.25 survive suppression (at most 3 × Maximum Matches + 5).
     Each is then refined level by level, in a window of ±2 pixels and one
     coarser step of angle and scale around it.
   - **Refinement:** the position by a parabola through the score map, and
     the angle by a parabola over the scores at ±1 Angle Step.
   - **Same sub-pixel phase for every pose.** The rotated template's canvas
     keeps the origin at the template's own fractional position, so poses
     are compared at the same sub-pixel phase. Without this, the angle
     grid picked a pose 2° off on a 0° instance.
   - **Output:** a list of `std.pattern_match` (model, position, angle,
     scale, score, pose, rank, source: the acquisition searched), the
     best one, Found and Count.
3. **Or match by edges** with `std.pattern.find_shape` (Rust, every
   build); see below.
4. **Fixture**: `std.fixture.make` or `std.fixture.found_in` from a
   match's `pose` — or, better, from the `pose` output of `find_shape` or
   `std.pattern.assess`, which is present only for one clear match.

## Edge matching: `std.pattern.find_shape`

Same model (`std.pattern_model`), same results (`std.pattern_match`), no
OpenCV. It compares the *direction* of edges, not gray values.

- **Model features.** Per pyramid level, the template's edge points: Sobel
  gradients (inside the model's mask), local maxima across the edge, at
  least a fifth of the strongest edge and Minimum Contrast; each point is
  moved onto the edge to a fraction of a pixel; at most Maximum Features
  (default 128) per level, thinned by spacing. Positions and directions
  are in the model's frame, so rotation and scale are applied to the
  points analytically; no template is resampled.
- **Score.** For a pose, each feature's direction is turned with it and
  compared with the image's gradient direction where the feature lands:
  the mean of cos (Polarity `same`, −1…1) or |cos| (`any`, 0…1).
  Image gradients below Minimum Contrast count 0. So a hidden edge lowers
  the score by its share, illumination and contrast change magnitudes but
  not directions, and the score is roughly the share of the model's edges
  that are visible and agree. It is not a probability.
- **Search.** The coarsest level is searched at every position, angle and
  scale, with an exact early exit (a pose stops once the remaining features
  could not reach the threshold), in bands of rows on several threads whose
  results are joined in row order (the result does not depend on the
  thread count). Maximum Poses bounds angles × scales (`too-many-poses`);
  cancellation is checked per row. Each hypothesis is refined level by
  level within ±2 pixels and one coarser step of angle and scale, then
  fitted to the image's edges by weighted least squares (each edge point
  looks ±2 px along its normal for the gradient peak; shift, rotation and,
  when searched, scale are solved; points without a clear peak take no
  part).
- **Evidence** (`std.shape_evidence`, one per match): features, supported
  (alignment ≥ cos 30°), coverage, mean alignment, the best score of a
  clearly different orientation at the same place (Rival), and the
  supported and missing points, drawn over the image.
- **Outcome** (`std.match_outcome`), what the search means for using a
  pose:

  | Outcome | When | Pose |
  | --- | --- | --- |
  | `found` | one match, clearly better than any other hypothesis | present |
  | `none` | nothing reaches Minimum Score | absent |
  | `multiple` | several instances asked for and found | absent |
  | `competing` | one asked for, another place within Ambiguity Margin | absent |
  | `ambiguous_orientation` | another orientation at the same place within the margin (a symmetric part) | absent |
  | `insufficient_evidence` | poses reach the score but not Minimum Coverage | absent |

  A failed search (bad input, budget, cancellation) is an invalid run, not
  an outcome. `std.pattern.assess` gives `none`/`found`/`competing`/
  `multiple` and the same optional Pose for any matcher's list (for
  example `find_pattern`'s).
- **Memory.** Per level only unit gradient directions are kept, as i16
  (4 bytes a pixel), built one level at a time; the gradients for the fit
  are computed only where the features are. For 4096 × 3000 that is about
  49 MB at full resolution plus 15 MB for the other levels and a transient
  12 MB plane: about 80 MB (estimated from the data structures, not
  measured).
- **Example:** `examples/industrial-localization/edge_localization.ovflow.json`
  (11 cases, default build).

## Seeing a match in two views

A match is a pose: it places the model's frame in the searched image's
frame, for images of the acquisition it was found in (its `source`). A
model is drawn in its own frame (its template's outline and axes at the
origin) and is itself placed in the training image's frame, for the
training image's acquisition; a loaded model's source is its template's,
so it places nothing over other images.

In the image viewer, the model's template (`std.pattern_model.fields`,
output Template) beside the searched image is linked through a match
(`relate_images`, kind `placed`; docs/image-viewer.md#linked-views):
centre, scale and the pointer's crosshair follow through the match's
exact pose, and the status line names it. With several matches they
relate the images differently, so the panes stay unlinked
(`ambiguous-placement`) until the person chooses one in the status line;
agents pass it as `through`. A match found in another image is never
used (`stale-fixture`). Views are not rotated: for a turned match only
the centre and scale follow, and the pane says so.

`examples/industrial-localization/inspect_matches.ovflow.json` shows this
on `two_brackets.pgm` (two brackets, at 0° and 25°);
`apps/desktop/e2e/localization.mjs` checks it in the built application.

## Model files

A model is prepared once and reused across runs and programs:

```sh
ov pattern save train_bracket.ovflow.json --output model --to bracket.ovpattern.json
```

or, the same operation for any type with a resource format
([ADR 0042](adr/0042-persistent-resources.md)):
`ov resource export train_bracket.ovflow.json --output model --to bracket.ovpattern.json`.
Existing files are not replaced without `--overwrite`; the files are read
back and verified before the command reports success. In the desktop
application, the inspector's **Save as file** on the model output does
the same; the toolbar's **Use a saved file** adds a `std.pattern.load`
node reading a saved model. Agents use the MCP tools `export_resource`,
`inspect_resource` and `reference_resource`.

This runs the training workflow once and writes three files:
- `bracket.ovpattern.json` (format `openvision.pattern`, version 1): name,
  version, algorithm, frame, origin, region, the template's placement in the
  model frame, and the checksum;
- `bracket.template.png`;
- `bracket.mask.png`, when the model has a mask.

Images never pass through the JSON. The training image's `source` is an
acquisition of one run, so it is not written; a loaded model's source is
its template's.

`std.pattern.load` reads the files back and recomputes the checksum from
the content. If the files were changed or mixed with another model's, it
fails with `checksum-mismatch`. A missing file is `pattern-not-found`, and
a malformed one `invalid-pattern-file`. A failed load is an invalid
inspection, not a part without a pattern.

`examples/industrial-localization` works this way: `train_bracket.ovflow.json`
prepares the model, and the inspection workflow loads
`bracket.ovpattern.json`. A CLI test checks that saving again gives the
committed files.

To search a region of interest, crop the image (`std.image.crop`) first.
Positions stay in the frame.

## Measured accuracy

The pattern (a bar, a disc and a dark square) is rendered with 4×
supersampling at known poses on a textured background
(`crates/ov-opencv/tests/pattern.rs`; Windows, OpenCV 4.14.0,
2026-12-10). It was trained on one instance at 0°. These are synthetic
images, not a claim about real parts. The search uses the default
automatic pyramid.

| Instance | Search | Position error | Angle error | Score |
| --- | --- | --- | --- | --- |
| 0°, at (62.3, 58.6) | −45…45° by 2° | 0.060 px | 0.545° | 0.932 |
| 37°, at (181.7, 92.2) | −45…45° by 2° | 0.153 px | 0.117° | 0.902 |
| −21.5°, at (110.4, 171.9) | −45…45° by 2° | 0.170 px | 0.376° | 0.940 |
| 10°, scale 1.15 | 0…20° by 2°, scale 0.9…1.25 by 0.05 | 0.089 px | 0.19° (found 9.81°) | — |

The scaled instance is found at scale 1.130, against a true 1.15. All
three instances are found and nothing else. The exhaustive and pyramid
searches agree within 0.3 px and 0.75° (tested). The tests assert bounds:
0.5 px and 0.75° without a scale search, and 1 px, 0.05 scale and 2° with
one. `examples/industrial-localization` checks six poses against ground
truth within 0.5 px and 1°.

## Performance

`crates/ov-opencv/examples/pattern_bench.rs`: release build, Windows 11,
OpenCV 4.14.0, 2026-12-10. The median of 3–5 runs. The 76 × 76 bracket of
the example, with an angle step of 1°. The errors are against the rendered
ground truth.

| Case | Image | Angles | Levels | Median | Found | Worst position | Worst angle |
| --- | --- | --- | --- | --- | --- | --- | --- |
| example size, exhaustive | 400 × 300 | −90…90° | 0 | 1 626 ms | 1/1 | 0.28 px | 0.51° |
| example size, pyramid | 400 × 300 | −90…90° | auto (2) | 73 ms | 1/1 | 0.23 px | 0.19° |
| example size, full turn | 400 × 300 | −180…180° | auto (2) | 91 ms | 1/1 | 0.19 px | 0.15° |
| 4K, exhaustive, narrow | 3840 × 2160 | 10…14° | 0 | 3 577 ms | 1/1 | 0.03 px | 0.29° |
| 4K, pyramid, narrow | 3840 × 2160 | 10…14° | auto (2) | 99 ms | 1/1 | 0.02 px | 0.27° |
| 4K, pyramid, full turn | 3840 × 2160 | −180…180° | auto (2) | 3 774 ms | 4/4 | 0.60 px | 0.36° |
| 4K, 3 levels, full turn | 3840 × 2160 | −180…180° | 3 | 652 ms | 4/4 | 0.60 px | 0.42° |

On the 4K image, one direct `cv::matchTemplate` (TM_CCOEFF_NORMED, one
pose) took 190 ms plain and 638 ms with a mask. Every pose is masked,
because a rotated template's canvas has empty corners. That masked
correlation dominates the exhaustive search.

Findings:
- The pyramid makes a full-turn search practical on the example image
  (91 ms).
- On 4K, a full turn at the automatic two levels still takes 3.8 s,
  because the top level is a 960 × 540 image.
- A third level (a 9-pixel template) found all four parts in 0.65 s. The
  automatic rule does not take it, since it bounds the template size
  rather than the image size.
- Choosing the level count from the image size as well is an open
  improvement.

## Geometric matching: evaluation

Roadmap M6 row 38 asks for an edge-based matcher where one is justified.
OpenCV's generalized Hough transform (`cv::GeneralizedHoughGuil`: edge
points voting for position, rotation and scale) was evaluated against
`find_pattern` with `crates/ov-opencv/examples/geometric_eval.rs`. The
bracket was searched over the full turn at 1° steps, at 33° and
(241.6, 132.3) in a 400 × 300 image, under five conditions. Release build,
Windows, OpenCV 4.14.0, 2026-12-10. The best Guil result over four
threshold settings (Canny 20/60 to 50/150, position votes 20–100, angle
votes 200–2 000) is shown:

| Condition | NCC (find_pattern) | Generalized Hough (Guil), best setting |
| --- | --- | --- |
| nominal | found, 0.19 px, 0.15°, 101 ms | 1.12 px, 3.00° (never closer), 5 ms |
| uneven lighting (×0.45 to ×1.25) | found, 0.09 px, 0.33°, 97 ms | 1.20 px, 3.00°, 4 ms |
| contrast reversed | not found (score below 0.5) | not found, or 18.5 px off |
| about 40 % occluded | found, 0.31 px, 1.38°, score 0.69 | not found, or 52 px off |
| clutter (bars and a disc) | found, 0.19 px, 0.15° | strongest vote on a distractor, 188 px off, at every setting |

Decision: OpenCV's generalized Hough transform is not added as a node.
- It is about 20× faster here.
- But its angle is quantised (3° off at a 1° step), with no subpixel
  refinement.
- It found nothing under occlusion and took a distractor in clutter at
  every setting.
- Like NCC, it depends on edge polarity.

The coverage manifest lists `GeneralizedHoughGuil` and
`GeneralizedHoughBallard` as excluded with this reason.

What the evaluation did show is where NCC is weak: contrast reversal,
and a score that drops under occlusion (0.69 here). That justified
`std.pattern.find_shape`, evaluated below.

## Edge matching: systematic evaluation

`crates/ov-opencv/examples/matcher_eval.rs` compares `find_shape`,
`find_pattern` (NCC, 1° steps) and generalized Hough (Guil, the best
setting above). The bracket is rendered (4 samples a pixel) at 8 seeded
random positions (subpixel) and angles (full turn) per condition, so no
method is tuned to one image; every method searches the full turn and
returns one match unless stated. Both matchers use Minimum Score 0.5
(the scores mean different things). A detection is correct within 2 px
and 2°; "False" counts reported matches that are not a part.

Machine: Intel Core Ultra 7 356H (16 logical processors), 31 GB, Windows
11, Rust 1.99.1 release build, OpenCV 4.14.0; 2026-12-10. Latency is one
call including model preparation; OpenCV uses its own threads,
`find_shape` std threads for its coarse level. Synthetic images: these
numbers compare methods on one machine and are no claim about real parts.

| Condition (640 × 480) | find_shape: correct, false, RMS / worst px, mean ° | NCC | Guil |
| --- | --- | --- | --- |
| nominal | 8/8, 0, 0.18 / 0.19, 0.17°, 30 ms | 8/8, 0, 0.14 / 0.25, 0.25°, 149 ms | 2/8, 5 false |
| uneven illumination (×0.45…1.25) | 8/8, 0, 0.17 / 0.21, 0.17° | 8/8, 0, 0.26 / 0.63, 0.19° | 4/8, 2 |
| brighter (+60) | 8/8, 0, 0.18 / 0.21, 0.17° | 8/8, 0, 0.64 / 1.09, 0.43° | 2/8, 2 |
| contrast reversed | Same: 0/8; Any: 8/8, 0, 0.17 / 0.21, 0.21° | 0/8 | 0/8 |
| reduced contrast (28 levels) | 8/8, 0, 0.17 / 0.19, 0.18° (score 0.98) | 8/8 (score 0.80) | 3/8 |
| blur (5 × 5 box) | 8/8, 0, 0.22 / 0.26, 0.26° | 8/8, 0, 0.22 / 0.54, 0.11° | 7/8 |
| noise (σ 15) | 8/8, 0, 0.18 / 0.22, 0.16° | 8/8, 0, 0.45 / 0.90, 0.24° | not run: one detection took over 3 min |
| occluded about 20 % (leg end) | 8/8, 0, 0.19 / 0.21, 0.44° (score 0.75) | 8/8, 0 (score 0.82) | 1/8, 4 |
| occluded about 40 % (leg end) | 1/8, 0 | 7/8, 1 | 0/8, 3 |
| occluded about 60 % (leg end) | 0/8, 0 | 0/8, 0 | 0/8, 3 |
| occluded about 40 % (hole end) | 8/8, 0, 0.42 / 0.51, 0.38° (score 0.60) | 8/8, 0, 0.49 / 0.82, 0.63° | 3/8, 1 |
| clutter and a mirrored look-alike | 8/8, 0, 0.19 / 0.21, 0.17° | 8/8, 0, 0.39 / 0.88, 0.21° | 1/8, 7 |
| missing hole | 8/8, 0 (score 0.90) | 8/8, 0 (score 0.89) | 2/8, 5 |
| scale 0.9–1.12, searched 0.85–1.15 | 8/8, 0, 0.15 / 0.21, 0.16°, 93 ms | 8/8, 0, 0.57 / 0.91, 0.12°, 649 ms | 4/8, 3 |
| three instances, 5 asked for | 24/24, 0, outcome `multiple` 8/8 | 24/24, 3 false | 8/24, 25 |
| symmetric bar (angle mod 180°) | 8/8, outcome `ambiguous_orientation` 8/8 (no pose) | 7/8, 1 | — |

| Image (nominal, 3 poses) | find_shape | NCC | Guil |
| --- | --- | --- | --- |
| 640 × 480 | 3/3, 0.18 px, 29 ms | 3/3, 0.09 px, 155 ms | 3/3, 1.2 px, 9 ms |
| 1920 × 1200 | 3/3, 0.19 px, 167 ms | 3/3, 0.18 px, 1 135 ms | 0/3 |
| 4096 × 3000 | 3/3, 0.18 px, 929 ms | 3/3, 0.67 px, 5 255 ms | 2/3, 1 false |

Fixed cost (a 96 × 96 image, model preparation included): find_shape
5.4 ms, find_pattern 7.7 ms. The whole table: run the program.

Findings:
- `find_shape` was correct in every condition except heavy occlusion of
  the part's distinctive end, with 0.15–0.22 px RMS on unoccluded parts
  and no false detection at Minimum Score 0.5. It is the only method that
  handles contrast reversal (Polarity Any) and the only one that says a
  symmetric part's orientation is undetermined instead of picking one.
- Its score is about the share of visible model edges: a part with its leg
  hidden (40 %) scores about 0.53. Lowering Minimum Score to 0.35 found
  5/8 at 40 % but also 3 false matches, and at 60 % only false ones (4,
  1 reported `insufficient_evidence`): with the leg hidden the remaining
  bar fits wrong poses too. NCC is better there (7/8 at 40 %). Heavy
  occlusion of the distinctive part of a model is a limit of this matcher.
- Faster than NCC at every size here (5.7× at 4096 × 3000), with its
  coarse level on several threads. Generalized Hough stays fastest and
  least accurate, and did not finish on the noisy image.

## Not yet

- Edge matching under heavy occlusion of a model's distinctive part
  (see the evaluation); weighting features by how distinctive they are.
- `find_shape` on colour images, and keeping prepared model features
  between runs (preparation is about 5 ms per call).
- An automatic level count that takes the image size into account.
