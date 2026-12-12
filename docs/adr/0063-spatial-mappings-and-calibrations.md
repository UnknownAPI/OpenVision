# ADR 0063 — Spatial mappings and calibrations

Status: accepted (M7-B).

## Context

Every geometry value names its frame, and similarity, affine and projective
transforms relate frames (ADR 0022, docs/projective.md). `std.calibration`
is one length per pixel of one frame (ADR 0032). M7 needs lens distortion,
which no matrix describes; a calibrated plane with a physical unit; a domain
outside which the mapping is not valid; and the identity of the calibration
in every result. An independent extension must be able to add a model.

## Alternatives

1. **A homography for everything.** Wrong for distortion.
2. **A closed enumeration of models** in the standard library. Extensions
   cannot add one.
3. **A trait in `ov-core`, carried by a custom value** (chosen).

For the place of calibration itself: in `ov-std` (it grows further and
every extension author must read it) or in **its own extension**
(chosen): `openvision.calibration`, crate `ov-calib`, `ov-core` only, pure
Rust, in every build. OpenCV's routines are added by `openvision.opencv`
where it is built in.

For the values: opaque Rust types only `ov-calib` can construct, or
**structures** (chosen): visible in the catalog, readable by expressions
and generic inspectors, constructible by any extension.

## Decision

### The contract (`ov_core::mapping`)

`PlaneMapping` maps positions of one plane frame to another:

- `info()`: `from`, `to`, class (`translation`, `rigid`, `similarity`,
  `affine`, `projective`, `nonlinear`), the **unit** of `to` in metres
  (absent: not physical), the **domain** (a polygon in `from`; absent:
  not limited), the image size it was made for, and the **reference** of
  the calibration (id, version, checksum);
- `map`, `unmap`: a position or a `MappingError` with a stable code
  (`mapping-singular`, `mapping-behind-camera`, `mapping-not-invertible`,
  `non-finite`). Neither looks at the domain;
- `jacobian`: exact where the model has one, else central differences.

`MappingValue` carries an `Arc<dyn PlaneMapping>` as type `std.mapping`,
registered by `ov-std`. `std.transform2d`, `std.affine2d`,
`std.homography` and `std.calibration` convert to it implicitly, and
`calib.calibration` does too. `Composed` and `Inverse` are mappings.

A caller that measures checks the domain: `MappingValue::map_within`
returns `outside-calibration`. Extrapolation is an explicit input of the
node and is reported in the result.

### Frames

A mapping relates names, as transforms do. The frames of a calibrated
station:

| Frame | Coordinates | Unit |
| --- | --- | --- |
| `image` (default) | raw sensor pixels, distorted; a crop or resized copy keeps this frame through its pixel mapping | px |
| `<image>.undistorted` | pixels of the ideal camera with the same matrix | px |
| `camera` | right-handed, x right, y down, z along the view | the calibration's |
| `target` | a target's feature coordinates | the target's |
| `plane` (named by the calibration) | the calibrated measurement plane, z = 0 | the calibration's |
| `part` … | a component fixture, from `std.transform2d` | its parent's |

Pixel (i, j) covers [i, i + 1) × [j, j + 1): the centre of the first pixel
is (0.5, 0.5), everywhere in OpenVision. OpenCV's convention (0, 0) is
converted in `ov-opencv` only; a principal point written by OpenVision is
0.5 larger than OpenCV's.

### A calibration

`calib.calibration` is one structure for every method: identity and
version; method; optional camera (matrix and distortion); optional plane
(a homography from undistorted pixels to the plane frame) with its unit;
optional pose; image size; domain; fitting quality; validation quality;
parameter covariance; target reference; camera profile; status; record of
its making. The mapping it gives is

```text
raw pixel → undistort (camera, if any) → homography → plane
```

One path for scale, similarity, affine, projective and full camera
calibrations. A calibration without a plane gives the mapping raw →
undistorted pixels, which is not physical.

A calibration describes the imaging geometry. A component's pose in one
run stays a fixture (`std.transform2d`), computed in the plane frame.

### Physical values

Plane coordinates are numbers in the plane's unit, like image coordinates
are numbers of pixels: the frame gives them their meaning.
`calib.plane_units` gives the `std.calibration` of the plane frame, so
every existing `std.measure.*`, fitting and caliper node works in the
plane and returns typed quantities. A rectified image carries its sampling
as the image's calibration, so the viewer's physical measurements work on
it unchanged.

## Geometry under a mapping

| Geometry | Affine and simpler | Projective | Nonlinear |
| --- | --- | --- | --- |
| point | exact | exact | exact to the model's inversion tolerance |
| vector | exact | refused: depends on the position (`mapping-position-dependent`) | refused |
| segment, line | exact | exact | polyline within a chord tolerance |
| circle | ellipse (circle under a similarity) | ellipse | polygon within tolerance |
| ellipse | ellipse | ellipse | polygon within tolerance |
| rectangle, rotated rectangle, box | polygon (rotated rectangle under a similarity) | polygon | polygon within tolerance |
| polygon, contour | vertices | vertices (edges stay straight) | adaptive subdivision |
| pose | similarity only; else the pose of the linearised mapping, marked approximate | approximate | approximate |
| mask, label map | nearest | nearest | nearest |
| scalar field, image | stated interpolation | stated | stated |

A shape that crosses the domain's edge or a singularity is refused whole.

## Consequences

- `ov-core` gains a small contract and knows no calibration.
- Measurement nodes are written once, against `std.mapping`.
- Existing `std.calibration` workflows are unchanged.

## Open questions

- 3D frames and transforms (M13, M18): `calib.pose3d` is the only 3D value.
- Linked views through a nonlinear mapping: the relation of two images is
  affine today (ADR 0032).
