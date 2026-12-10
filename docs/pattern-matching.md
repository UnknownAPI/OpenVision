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
3. **Fixture**: `std.fixture.make` from a match's `pose`.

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

What the evaluation does show is where NCC is weak: contrast reversal,
and a score that drops under occlusion (0.69 here). A matcher that scores
the agreement of gradient directions, ignoring their sign, is the
justified next step for those cases. It is not implemented in M6.

## Not yet

- A gradient-direction (polarity-invariant) matcher; see the evaluation
  above.
- Desktop authoring of a pattern model.
- An automatic level count that takes the image size into account.
