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

## Surface inspection — `std.inspect.surface`

Finds defect candidates on a surface without a reference image, by
classical means only (no learned model; those are Milestone 6.5).

Every inspected pixel (Care Mask non-zero, gray8, the image's size) is
compared with the mean of the *inspected* pixels in a Background Size ×
Background Size window around it (summed-area tables, so the cost does
not depend on the window). Pixels brighter or darker than that local
background by more than Tolerance form regions (8-connected, labelled
separately per polarity); regions of at least Minimum Area are defects.
A defect whose oriented length-to-width ratio is at least Scratch
Elongation and whose length is at least Scratch Length is a `scratch`,
the others `bright_spot` or `dark_spot`.

Outputs: Defects (`List<std.defect>`), Defect Mask (0/255, the defects
kept), Contrast (|deviation|, gray8) and `std.surface_statistics`:
inspected pixels, defect pixels, **defect ratio** (defect over inspected
pixels — the contamination measure), counts per kind and the mean
|deviation| (a texture or noise level).

**Shared result type.** `std.defect` — kind (an open string vocabulary),
polarity (`std.deviation_polarity`), region (`std.blob`), contrast (mean
|deviation|) and peak — is the type later defect producers use too: a
learned anomaly or segmentation model (M6.5, M8.5) reports its classes as
kinds, so workflows, overlays and outcome rules need no change.

Background Size must be larger than the defects (a defect as large as
the window is partly averaged into its own background) and smaller than
the scale of illumination changes.

Tests (`inspect.rs`): a 200 × 120 surface lit from 100 to 160 gray
levels with a ±4 texture has no defect; with a bright spot, a dark spot
and a dark 2 px scratch the three are found and classified, the bright
spot's centroid within 0.5 px; a care mask restricts the inspection;
an even window is refused.

**Work restricted to the care region.** Only care pixels are inspected and
each one's background is the mean of the care pixels in its window, so
the tool works on the bounding box of the care mask, one pixel larger so
that a defect touches the edge of the region only where it touches the
image's edge. Every output is what the whole image gives (pixels of
`mask` and `contrast`, statistics exactly; defect geometry within 1e-9
from the order of sums): `surface_on_the_care_region_equals_the_whole_image`.
Without a care mask the whole image is the region.

## Distributed gap measurement — `std.inspect.gaps`

Measures a gap (or any width between two edges) at Samples calipers
evenly spaced along a rotated rectangle: the calipers stand along its
width and search across its height. Each caliper looks for an edge pair
with the caliper's pair rules (`std.caliper.find_pair`: transitions of
the first and second edge, a candidate width range, a selection), shared
in code with it (`caliper::choose_pair`).

Every caliper is a **sample** (`std.width_sample`): its station, its
status, its width and offset when it found a pair, its edges, and
whether it is within the tolerance (Lower ≤ width ≤ Upper, |offset| ≤
Maximum Offset). A caliper without a pair stays in the list with its
status (`no_edge`, `missing_first`, …) and **no width** — never 0.
Statistics (`std.width_statistics`, absent when no sample is valid):
samples, valid, invalid, **coverage** (valid over placed), mean,
minimum, maximum, standard deviation, out of tolerance, maximum |offset|.
All Within is true only when every sample is valid and within.

The region can be in a fixture's frame (Fixture); results are in the
image's frame, widths in its frame units. Samples draw as the line
between their edges and their station; the calipers as rectangles.

## Bead inspection — `std.inspect.bead`

Inspects a bead — glue, sealant, a weld seam — along its expected
centre line, a polygon (open, or Closed). Stations are evenly spaced by
arc length (the middles of Samples equal parts); each caliper stands
across the path (Search Length long) and measures the bead as an edge
pair. Besides the outputs of the gap tool:

- **offset** of each sample: the bead's centre from the path along the
  normal (displacement); Maximum Offset bounds it;
- **width violations** and offset violations: Out of Tolerance;
- **missing segments** (`std.path_segment`): runs of consecutive samples
  without a bead, with their length (samples × spacing in the image's
  frame); on a closed path a run across the start wraps around (First
  after Last);
- **Longest Missing** and **Continuous** (no missing segment).

Tests (`inspect.rs`, synthetic images): a gap widening from 4 to 8 px
measured within 0.1 px at every caliper, the closed stretch an invalid
sample with status and no width, coverage 11/12; the same gap through a
fixture turned 90° (stations in the image's frame within 10⁻⁶); a
6 px bead on a 72-gon path within 0.15 px, a missing 40° arc as one
segment of 4 samples, a gap across 0° wrapping from sample 34 to 1, a
complete bead continuous; a bead displaced by 2 px with maximum offset
within 0.15 px and two thirds of the samples beyond 1 px; inverted
tolerances, a one-vertex path and zero samples refused with codes.

Limits (all three width tools): straight calipers (a bead on a tight
curve is measured across the chord's normal); widths in frame units — a
calibration is applied downstream (`std.measure.*`); one pair per
caliper.

## Presence and assembly — `std.inspect.presence`

Checks the components of an assembly. Regions are the expected places of
the components (rotated rectangles, in the image's frame or a fixture's;
a fixture moves, turns and scales them). For each, the measure over the
image pixels whose centres lie inside it — Mean Intensity, or Foreground
Ratio (share above Threshold) — decides:

- **present**: within Present Minimum..Present Maximum;
- **absent**: outside it;
- **unknown**: less than Minimum Coverage of the region lies on the image
  (coverage: pixels inside over the pixels the region covers).

Outputs every component (`std.presence_item`: index, state, value,
coverage, region in the image's frame; absent ones draw crossed out),
the three counts and Complete (every component present). Unknown is
never counted as present.

Tests: a board with three of four components (states in order, the
mean of a present one exactly its gray level); the foreground ratio and
a region half off the image (`unknown`); the board turned 25° and moved,
checked through a fixture, and refused without it (`frame-mismatch`).
Assembly checks that need more than a gray-level measure compose the
other tools per region (a pattern match, a blob count, a code read) in a
For Each over the regions.
