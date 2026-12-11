# Debugging exercise: every good part is rejected

A real exercise on the macaroni1 surface inspection
([../surface-inspection/inspect_surface.ovflow.json](../surface-inspection/inspect_surface.ovflow.json)).
A colleague changes one parameter and reports that every image is now
`bad`. Below are the steps an engineer takes with OpenVision's own tools,
with the outputs they actually produced.

## 1. Reproduce on one known-good image

```sh
ov run surface-inspection/inspect_surface.ovflow.json \
  -i image_path=../cache/visa/extracted/macaroni1/Data/Images/Normal/0000.JPG \
  -i tolerance=20 -i edge_margin=0
```

```
outcome = "bad"
parts = 4
reason = "surface"
score = 2512
statistics = {inspected_pixels: 55872, defect_pixels: 2512, defect_ratio: 0.0449…,
              bright_spots: 8, dark_spots: 4, scratches: 6, mean_deviation: 6.30}
```

The same image with the tuned settings (`edge_margin=12`) scores 37 and is
`good` (the test suite
[inspect_surface.ovtest.json](../surface-inspection/inspect_surface.ovtest.json)
pins that). The four parts are found, so the fault is in what is
inspected, not in what is located.

## 2. Look at what the surface check found

`--trace debug` prints every output value, including each defect region:

```sh
ov run surface-inspection/inspect_surface.ovflow.json -i image_path=… -i tolerance=20 -i edge_margin=0 --trace debug
```

The defects are all `bright_spot` or `scratch` regions with low solidity
(0.40–0.56), aspect ratios of 2.7–4.0, outlines with holes, and contrast
just above the tolerance (mean intensity 22–27 against 20). These are thin
bands, not spots. Their centroids lie on the outlines of the parts
(compare them with `part_blobs[i].outline`). In the desktop editor, select
`defect_outlines` and switch its overlay on over `small:image`: the red
regions trace the rims of the macaroni.

## 3. Find the cause

`care` is the region the surface check is allowed to look at. It is the
part mask eroded by `edge_margin * 2 + 1` pixels. With `edge_margin=0`
the kernel is 1 pixel, so nothing is eroded: the bright rim of each part,
where intensity changes sharply against the dark green background,
contrasts with its local background window (`background_size` 31 px) and
is reported as a defect. Show `care` and `defect_mask` side by side in the
editor (the split view); the overlap is the rim.

## 4. Fix, and prove the fix

Restore the margin (12 px at half resolution for macaroni1, as chosen on
the tuning profile), then rerun the regression suite:

```sh
ov test surface-inspection/inspect_surface.ovtest.json     # 3 of 3 cases passed
```

Then rerun the held-out evaluation before trusting the change:

```sh
node scripts/evaluate.mjs surface surface-inspection/evaluate_surface.ovflow.json macaroni1 evaluation \
  --truth ground_truth_path --score score \
  --set '{"tolerance":20,"edge_margin":12,"reject_area":100,"review_area":60}'
# flagged balanced accuracy 0.680, AUROC 0.767, Dice 0.299
```

## What the exercise shows about the platform

- The outputs needed to diagnose the problem are already there: structured
  defects with shape statistics, the care mask, the contrast image. No
  printing or extra nodes were needed.
- `--trace debug` is complete but very long for lists of regions (here 18
  defects with full outlines). A summary mode for lists would make the
  first look quicker.
- In the editor, overlays and split views make the rim obvious within
  seconds. From the CLI, the same conclusion takes reading coordinates.
