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
   - **Refinement:** the position by a parabola through the score map, and
     the angle by a parabola over the scores at ±1 Angle Step.
   - **Output:** a list of `std.pattern_match` (model, position, angle,
     scale, score, pose, rank), the best one, Found and Count.
3. **Fixture**: `std.fixture.make` from a match's `pose`.

To search a region of interest, crop the image (`std.image.crop`) first.
Positions stay in the frame.

## Measured accuracy

The pattern (a bar, a disc and a dark square) is rendered with 4×
supersampling at known poses on a textured background
(`crates/ov-opencv/tests/pattern.rs`; Windows, OpenCV 4.14.0,
2026-12-10). It was trained on one instance at 0°. These are synthetic
images, not a claim about real parts.

| Instance | Search | Position error | Angle error | Score |
| --- | --- | --- | --- | --- |
| 0°, at (62.3, 58.6) | −45…45° by 2° | 0.120 px | 0.105° | 0.954 |
| 37°, at (181.7, 92.2) | −45…45° by 2° | 0.162 px | 0.038° | 0.902 |
| −21.5°, at (110.4, 171.9) | −45…45° by 2° | 0.182 px | 0.550° | 0.931 |
| 10°, scale 1.15 | 0…20° by 2°, scale 0.9…1.25 by 0.05 | 0.128 px | 1.36° (found 8.64°) | — |

All three instances are found and nothing else. With the scale searched
too, the angle refinement is weaker (1.36° error on a 2° grid). The tests
assert bounds: 0.5 px and 0.75° without a scale search, and 1 px, 0.05
scale and 2° with one.

## Not yet

- A geometric (edge-based) matcher.
- Coarse-to-fine pyramids.
- A model file with a loader.
- Desktop authoring of a pattern model.
- An industrial localisation example.
- 4K timings.
