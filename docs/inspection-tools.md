# Inspection tools (M6-H)

Inspection tools of the standard library (`crates/ov-std/src/inspect.rs`,
pure Rust, every build). They are composed from the same operations as the
rest of the library — frames and transforms, labelling and blob analysis,
calipers — and add no execution mechanism.

Common rules:

- **Evidence, not verdicts.** A tool reports images, regions, statistics
  and a status. It never outputs a single pass/fail: the workflow decides
  with its own tolerances (an expression, a range check, an outcome
  table), so the same evidence serves good / bad / to clean / unknown.
- **Invalid is not bad.** When the inspection cannot be made, the
  evidence is absent and the status says why (`registration_failed`,
  `insufficient_overlap`, …). A workflow must not read a missing
  comparison as a good part. Wrong inputs (formats, sizes, frames,
  ranges) fail the run with a stable code.
- **Regions are `std.blob`.** Defect regions use the blob type of
  segmentation (outline, centroid, bounds, intensity statistics), so
  every blob consumer, overlay and filter works on them.

## Golden-image comparison — `std.inspect.golden`

Compares a gray8 image with a reference image of a good part.

**Placement.** The reference is placed on the image through frames: its
own placement (`to_frame`), then — with Registration *Alignment* — a
`std.transform2d` from the reference's frame to the image's (typically a
pattern match's pose), then the inverse of the image's placement. With
Registration *Same Frame* both images must be in one frame. Each image
pixel centre is mapped into the reference and sampled bilinearly; pixels
outside the reference, or outside its Care Mask (gray8, the reference's
size, nearest pixel), are not compared.

**Registration failure.** Registration *Alignment* without an alignment
(the locating step found nothing) gives status `registration_failed` and
no evidence. When the compared pixels are fewer than Minimum Coverage
(default 0.9) of the pixels the reference or its care mask covers
(counted in the reference's grid, scaled by the mapping's area ratio),
the status is `insufficient_overlap`.

**Difference and defects.** The signed difference image − reference,
optionally minus its mean over the compared pixels (Brightness *Match
Mean*), is thresholded by Tolerance (gray levels) for the chosen
Deviation (either, brighter, darker). Connected regions (8-connected) of
at least Minimum Area pixels are the defects: the mask holds exactly
their pixels and they are listed as blobs, with intensity statistics of
the absolute difference.

Outputs: Difference (|difference| after brightness matching, gray8,
saturated at 255; 0 where not compared), Defect Mask (0/255), Defect
Regions, and Statistics:

| Field | Meaning |
| --- | --- |
| `compared_pixels` | image pixels with a reference value |
| `coverage` | compared over covered pixels, 0 to 1 |
| `mean_difference` / `max_difference` | absolute, gray levels, after brightness matching |
| `brightness_offset` | the mean subtracted (Match Mean), else 0 |
| `defect_pixels`, `defect_count`, `largest_defect` | of the regions kept |

Tests (`inspect.rs`, synthetic parts): a good part has no defect and a
zero difference; a dark spot of radius 4 is one region of 40–60 pixels
whose centroid is within 0.6 px; a part shifted by (6, −3) has defects
unaligned and none through its alignment; missing alignment and an
alignment off the image give the two statuses without evidence;
brightness matching removes a 10 % gain; polarity selects darker or
brighter spots; the care mask and Minimum Area exclude defects; wrong
frames, sizes and ranges fail with codes.

Limits: gray8 only; similarity alignments only (a `std.transform2d`);
no sub-pixel registration refinement (the alignment is used as given);
no tolerance band from several golden images (a variation model) yet;
bilinear sampling smooths edges of a rotated reference, so edges of a
registered part show small differences — keep Tolerance above them or
give a care mask that excludes edges.
