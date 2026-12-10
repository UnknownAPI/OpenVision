# Industrial localization

A bracket is localised by pattern matching and then inspected through the
fixture made from its pose. Needs a build with the `opencv` feature
(docs/opencv.md); without it the workflow is refused with
`capability-unavailable`.

1. The pattern model is prepared once. `train_bracket.ovflow.json` trains
   it on a 76 × 76 px region of `reference.pgm` centred at (120, 100); that
   centre is the bracket's origin. `ov pattern save` writes it to
   `bracket.ovpattern.json` and `bracket.template.png`. The inspection
   workflow loads that file (`std.pattern.load`) and checks its checksum.
2. `opencv.imgproc.find_pattern` searches the image from −90° to 90° in
   2° steps, with a minimum score of 0.75. The score is a correlation, not
   a probability.
3. The best match's pose (frame `bracket` → `image`) becomes a dynamic
   fixture (`std.fixture.found_in`).
4. The hole (radius 3 px at (16, 0) in the bracket's frame) is measured
   through the fixture with `std.roi.statistics`.
5. The outcome is `good`, `no_hole`, or `not_found` when no match reaches
   the minimum score. Not finding the bracket is a valid result, not an
   invalid inspection.

## By edges, without OpenCV

`edge_localization.ovflow.json` is the same inspection with the edge
matcher `std.pattern.find_shape` (docs/pattern-matching.md): the full turn
is searched, the minimum score is 0.6 (mean alignment of the model's edge
points), and it runs in the default build. Its published `match_outcome`
says whether the pose is one clear match. `edge_localization.ovtest.json`
checks the same images with the same tolerances (0.5 px, 1°), plus
`two_brackets.pgm`, where a single match asked for is `competing`.

```sh
cargo run -p ov-cli -- test examples/industrial-localization/edge_localization.ovtest.json
```

## Images and ground truth

`node generate.mjs` recreates the images. They are deterministic and
rendered with 4× supersampling. The bracket's frame:
- the bar is |x| ≤ 32, |y| ≤ 7;
- the leg is −32 ≤ x ≤ −20, 7 < y ≤ 28;
- the hole is centred at (16, 0) with radius 4.5.

| Image | Origin (px) | Angle | Notes |
| --- | --- | --- | --- |
| `nominal.pgm` | (210.0, 150.0) | 0° | |
| `shifted.pgm` | (143.4, 187.7) | 0° | |
| `rotated.pgm` | (241.6, 132.3) | 33° | |
| `rotated_far.pgm` | (168.2, 158.9) | −71° | |
| `no_hole.pgm` | (205.5, 151.2) | 15° | the hole is missing |
| `clutter.pgm` | (262.8, 118.4) | −20° | among bars and a disc that are not brackets |
| `empty.pgm` | — | — | no bracket |
| `two_brackets.pgm` | (120.0, 110.0) and (280.5, 190.2) | 0° and 25° | two brackets, for `inspect_matches.ovflow.json` |

`industrial_localization.ovtest.json` checks every pose within 0.5 px and
1°.

These values were measured with `ov run` on Windows (debug build, OpenCV
4.14.0, 2026-12-10), with the default automatic pyramid:

| Image | Found at | Angle | Score |
| --- | --- | --- | --- |
| `nominal.pgm` | (209.99, 149.99) | 0.04° | 0.978 |
| `shifted.pgm` | (143.42, 187.56) | −0.63° | 0.920 |
| `rotated.pgm` | (241.59, 132.32) | 32.88° | 0.948 |
| `rotated_far.pgm` | (168.15, 158.99) | −71.00° | 0.944 |
| `no_hole.pgm` | (205.37, 151.13) | 15.05° | 0.891 |
| `clutter.pgm` | (263.00, 118.26) | −19.59° | 0.957 |

These are synthetic images, not a claim about real parts. In this debug
build the search takes 70–89 ms per image. The exhaustive search
(Pyramid Levels 0) took about 0.9 s. Release timings are in
docs/pattern-matching.md.

## Running it

```sh
. native/opencv/env.sh
# Prepare the model again (the committed files are its output):
cargo run -p ov-cli -- pattern save examples/industrial-localization/train_bracket.ovflow.json --output model --to examples/industrial-localization/bracket.ovpattern.json
cargo run -p ov-cli --features opencv -- test examples/industrial-localization/industrial_localization.ovtest.json
cargo run -p ov-cli --features opencv -- run examples/industrial-localization/industrial_localization.ovflow.json --input image_path=rotated.pgm
```

The MCP test `an_agent_locates_a_part_by_pattern_matching` runs the same
workflow through the agent tools and checks that the run has overlays: each
match is drawn as axes with its score.

In the desktop application (Windows, a debug build with OpenCV), the
scenario `apps/desktop/e2e/localization.mjs` covers both workflows:
- It opens `train_bracket.ovflow.json` and runs it: the model has the
  CLI's checksum.
- It drags the training region (a variable) larger in the image; the next
  run trains a 92 × 92 template, and saving writes the new region.
- It opens `industrial_localization.ovflow.json` on `rotated.pgm`: x, y,
  angle, score and outcome equal what `ov run --json` gives, and the
  match is drawn over the image as an overlay layer.

Saving a trained model as a file is a CLI command (`ov pattern save`);
the desktop application has no command for it yet.

## Seeing the matches

`inspect_matches.ovflow.json` loads the model, exposes its template
(`std.pattern_model.fields`) and finds up to four brackets in
`two_brackets.pgm` (`ov run` on Windows, debug, OpenCV 4.14.0: (120.01,
110.01) and (280.44, 190.13)). In the desktop application, show the
template and compare it with the loaded image: the views are linked
through the match chosen in the comparison pane's status line
(docs/pattern-matching.md, "Seeing a match in two views").
