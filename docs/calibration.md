# Calibration and physical measurement

**Implemented** (M7, [ADR 0062](adr/0062-matrices-and-statistics.md) to
[0065](adr/0065-uncertainty-and-conformance.md)). Extension
`openvision.calibration` (`crates/ov-calib`), pure Rust, in every build.

A calibration says how positions in an image relate to positions on a
physical plane. Without one, OpenVision gives pixels. It never derives
millimetres from an assumed size of a part.

- What to try first: [examples/calibration](../examples/calibration/README.md).
- The contract of a mapping: [mappings.md](mappings.md).

## The way to a measurement

| Step | Nodes | Command line |
| --- | --- | --- |
| Describe the target | `calib.target.grid`, `.points`, `.load`, `.draw` | `ov calibration target` |
| Find it in images | `calib.target.detect`, `calib.observation.*` | `ov calibration detect` |
| Compute | `calib.planar.estimate`, `calib.camera.estimate`, `calib.scale.*` | `ov calibration fit` |
| Judge it with other images | `calib.calibration.validate` | `ov calibration validate` |
| Use it | `calib.calibration.load`, then `calib.measure.*` | `ov calibration measure` |
| Decide | `calib.conform.*` | `ov calibration measure --lower … --upper …` |

The [Calibration Studio](desktop.md) does the same on screen, and an agent
does it with the `calibration_*` tools ([mcp.md](mcp.md)). All of them run
ordinary workflows on the ordinary engine ([ADR 0064](adr/0064-calibration-studio-service.md)).

## Choosing a calibration

| Situation | Use | Assumes |
| --- | --- | --- |
| A scale is known from a data sheet | `calib.scale.stated` | everything; nothing was measured |
| Two or more known distances | `calib.scale.known_distances` | sensor parallel to the plane, no distortion |
| Sensor parallel to the plane | `calib.planar.estimate`, similarity | no tilt, no distortion |
| Different scale in x and y | the same, axis scale or affine | no perspective |
| Camera tilted | the same, projective | no distortion |
| Visible lens distortion | `calib.camera.estimate`, then the plane with that camera | focus, zoom and aperture unchanged since |

A calibrated plane holds for points **in that plane**. A part 5 mm high, seen
from 500 mm, measures about 1 % too large on the plane below it, and the
stated uncertainty does not know it. Put the target at the height that is
measured, or say how high the part is: `calib.calibration.at_height`
(`ov calibration at-height`; *Part height* when the studio saves) moves the plane towards the camera by a stated
height with a stated uncertainty. It needs a plane estimated **with a
camera**; a homography alone does not say what a height does to the picture.
The result is a calibration of its own (`plane.up_8mm`) that nobody validated
yet. Example H measures a part 8 mm thick: 9.996 mm for a hole of 10 mm on its
top, 10.59 mm on the plane of the table.

Camera models: pinhole; radial-tangential (k1, k2, p1, p2, k3); rational
(eight coefficients); fisheye (four); orthographic, as an approximation for
a telecentric lens and for scale only. Other optics are an extension's
`PlaneMapping`.

## Targets

Checkerboard, symmetric and asymmetric circle grid, ChArUco, and free points.
Columns and rows count **features**: the inner corners of a checkerboard.

- Coordinates are nominal unless `certified` is set. Printing a target at
  100 % does not verify its size.
- `uncertainty` is the standard uncertainty of a position. Left open, every
  measurement lists the target's dimensions as not evaluated.
- A plain checkerboard or square circle grid looks the same after half a
  turn. The result says so; ChArUco and asymmetric grids have no such
  ambiguity.
- The image of a disc's centre is not the centre of its image. Give the
  estimation the diameter of the discs and it accounts for that.

With OpenCV in the build there are further detectors
(`opencv.calib3d.find_chessboard`, `find_circles`,
`opencv.objdetect.find_charuco`). The studio offers them by itself.

## What an estimation tells

- **Residuals** of every feature and every view, in pixels.
- **Warnings**: few views, no tilt, the same place, empty parts and corners of
  the image, blurred views, correlated parameters.
- **Coverage** of the image by features.
- **Covariance** of the parameters, carried into every measurement.
- **Region** in which the calibration holds: around the observed features.

A small residual is not accuracy. A wrong principal point moves every fitted
pose a little and leaves no residual. Example B has a residual of 0.016 px and
projects at a given pose 0.23 px off.

Nothing is made up when an estimation fails: it ends with a code
([execution-model.md](execution-model.md)) and no matrix.

**Validation** uses views that took no part in the estimation; using a view
for both is refused (`validation-not-independent`). `placement` says whether
the target stayed where it was. Validation with the same target shows how well
the calibration predicts that target, not how long a millimetre is. Only a
reference with known uncertainty shows that.

## Files

| File | Holds |
| --- | --- |
| `*.ovtarget.json` | a target |
| `*.ovobservations.json` | the project: target, views, what was found, corrected or left out, and why |
| `*.ovcalib.json` | a calibration with its quality, record and checksum |

A workflow names a calibration by path, version and checksum
(`calib.calibration.load`). Another version or another content is refused
(`resource-pin-mismatch`), a changed file too (`calibration-changed`). The
checksum leaves out the status and the notes, so a person can approve or
withdraw a calibration without a new version. A withdrawn one stops every
workflow that loads it (`calibration-invalidated`).

`calib.calibration.check_image` compares frame and size of an image with the
calibration. It cannot see that a camera was moved or a lens refocused.
`calib.calibration.check_marks` can: it compares marks fixed to the plane
with their places in every image, and gives `unmoved`, `moved`, or neither
when a mark was not found. Shift, turn and scale say what happened; a scale
other than 1 points to height, zoom or focus. Map the places of the marks with
the calibration right after it was made, so that its own error cancels. Four
marks near the corners of the image are a good number. A change that leaves
them in place is not seen.

## Measuring

Positions found in the **raw image** are mapped to the plane, and the
measurement is made there. That is more exact than measuring in a rectified
image and needs no resampling.

Every result is a record (`calib.length_result`, `area_result`,
`angle_result`) with:

- a **status**: `valid`, `outside_calibration`, `unavailable` (the feature was
  not found) or `invalid`. Only a valid one has a value;
- the value with its unit, the standard and the expanded uncertainty;
- the **budget**, one line per source, and what was **not evaluated**;
- method, calibration, frames and the measured positions.

| Measurement | Node |
| --- | --- |
| distance, point to line, width or gap, segment, path | `calib.measure.distance`, `.point_line`, `.width`, `.segment`, `.path` |
| diameter, centre distance, ellipse axes | `.circle`, `.centre_distance`, `.ellipse`, `.disc` |
| rectangle sides and squareness, angle | `.rectangle`, `.angle` |
| distances along a row of holes or pins | `.spacing` |
| roundness, straightness, parallelism, perpendicularity | `.roundness`, `.straightness`, `.parallelism`, `.perpendicularity` |
| deviation from a nominal position | `.position` |
| area of a polygon, a mask, every label | `.polygon_area`, `.mask_area`, `.label_areas` |

Areas sum what each pixel covers on the plane, so they hold under perspective
and distortion. `std.blob`'s `contour_area` keeps its meaning (ADR 0061). A
mask from a model has the resolution of the model, not of the photograph:
example E compares such an area with one from a refined edge.

**Lines and the lens.** A lens bends a straight edge, and a line fitted in the
image then lies beside it at its middle and its ends. Nodes that take a line
therefore read it where it crosses the edge, at 1/√3 of its half length: give
them the length of the edge (`span`). In example H this is the difference
between 36.005 mm and 36.15 mm for a width of 36 mm.

**Form and place** are engineering indicators of one edge in one image, not an
evaluation of tolerances after ISO 1101. Each is the width of a band that
holds every position, so noise alone makes a perfect part look bad, and more
so with more positions. `from_noise` says how much: the hole of example H
has a roundness of 0.011 mm where noise alone gives 0.010 mm, so nothing is
known of its form. Give these nodes all positions found (`points`), not the
`inliers` of a robust fit: what such a fit leaves out may be the defect. A
position tolerance on a drawing is a diameter, twice the distance
`calib.measure.position` gives.

Parts that move: `calib.fixture.on_plane` gives the pose of a part on the
plane, in its unit. Regions and nominal positions then follow the part.

Classical and model-made features are treated alike: a measurement takes
positions, masks or labels and does not know who found them.

## Uncertainty

A budget can hold:

1. **localisation**: `sigma`, the standard deviation of a position in pixels.
   It has to be stated, from repeated measurements or a fit;
2. **calibration parameters**: from their covariance;
3. **the target's dimensions**: from the target, if stated;
4. **further sources** (`sources`): temperature, height of the part, a
   certificate, each as type A or B with distribution and sensitivity.

They are combined linearly or by Monte Carlo with a recorded seed. Sources of
one correlation group are added before squaring.

What is not known is **listed, not guessed**: `not_evaluated` names it, and
the stated uncertainty does not contain it. A missing uncertainty is none, not
zero.

The expanded uncertainty is the coverage factor (2 by default) times the
standard uncertainty. That is about 95 % only for a normal distribution and
enough observations.

## Conformance

| Rule | Near a limit |
| --- | --- |
| Simple Acceptance | the value decides |
| Guarded Acceptance | passes only inside the limits less the guard band |
| Guarded Rejection | fails only outside the limits plus the guard band |
| Uncertainty Interval (default) | **indeterminate** within the guard band |

The guard band is the expanded uncertainty times a factor. Four outcomes are
kept apart: `pass`, `fail`, `indeterminate` (the uncertainty leaves it open)
and `invalid` (nothing was measured). Only the workflow says what happens to
the last two.

`require_complete` makes a decision indeterminate
(`uncertainty-incomplete`) while anything is listed as not evaluated.

No rule is right for every application: who bears the risk decides. Using one
claims no compliance with a standard.

## Repeated measurements

`calib.repeatability.*` gives mean, spread and, with a reference, the bias. It
asks **what was repeated**: the same image shows that the computation is
deterministic, new images of the same part its repeatability. It is no gauge
study.

## Corrected images

`calib.view.undistorted` and `calib.view.plane` describe the grid;
`std.image.warp` resamples and gives a mask of valid pixels
([mappings.md](mappings.md)). Use corrected images to look at or to feed a
model, and raw positions to measure.

## Accuracy

Three things are kept apart:

| | Shown by | Result here |
| --- | --- | --- |
| **Numerical correctness** | exact and simulated data; a second implementation | exact data returned to 10⁻¹² mm; projections within 3·10⁻¹³ px of OpenCV's |
| **Prediction of a target** | photographs kept apart | 0.18 px for thirteen photographs |
| **Physical accuracy** | an independently measured reference | **not shown**: no such part was available |

Compared with OpenCV 4.14.0 on the thirteen photographs of
`examples/calibration/opencv-left` (`crates/ov-opencv/tests/calibration.rs`,
Windows):

| | OpenCV | OpenVision |
| --- | --- | --- |
| Estimation from the same corners: fx, residual | 533.12013 px, 0.172011 px | 533.12014 px, 0.172011 px |
| Pose from the same corners | — | within 10⁻⁵ rad and 0.01 mm |
| Residual with each one's own corners | 0.256 px; 0.195 px with `cornerSubPix` 5, 0.180 px with 8 | 0.172 px |
| Simulated board with noise, corners from the truth | 0.16 px; 0.04 px with `cornerSubPix` 5 | 0.02 px |

Without noise our detector is still about 0.014 px off: the limit of what it
localises. This depends on sharpness and contrast and is not promised for
other images.

## Limits

- One camera and flat targets. No stereo, no hand-eye calibration, no 3D
  reconstruction.
- Estimating the shape of the target together with the camera is not
  supported.
- A moved camera or a changed focus is only noticed with marks in the picture
  (`calib.calibration.check_marks`). A part at another height is not
  noticed; a known height can be stated.
- The telecentric case is a scale, not a model of the lens.
- Nothing here is a certified or accredited measurement.
