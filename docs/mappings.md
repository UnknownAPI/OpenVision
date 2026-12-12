# Mappings between frames

**Implemented** (ADR 0063, SDK 0.12): the contract `ov_core::PlaneMapping`,
the type `std.mapping`, geometry under any mapping, and image resampling
through one.

A mapping takes positions of one named frame to another, there and back. It
knows what class it is, the physical unit of the frame it leads to (if any),
the region it is valid for, and the calibration it comes from. These convert
to `std.mapping` where one is expected:

| Value | Mapping |
| --- | --- |
| `std.transform2d` | similarity |
| `std.affine2d` | affine |
| `std.homography` | projective |
| `std.calibration` (a pixel size) | from its frame to `<frame>.plane`, in the unit the size was written in |
| `calib.calibration` | raw image → measurement plane, through lens distortion where there is any |
| an extension's own model | whatever it implements |

## Rules

- **Frames are checked.** Geometry of another frame fails with
  `frame-mismatch`; Compose requires the first to end where the second
  starts.
- **The valid region is checked.** A position outside it fails with
  `outside-calibration`. *Allow Extrapolation* permits it, and Map Point
  says when it happened. A shape that leaves the region fails whole.
- **The horizon is checked.** Beyond the horizon of a projection a formula
  still gives numbers; the mapping gives `mapping-behind-camera`.
- **A composition keeps a physical unit** only when the second mapping
  itself is physical, or only moves and turns.

## Geometry

| Geometry | Up to affine | Projective | Nonlinear |
| --- | --- | --- | --- |
| point, points | exact | exact | exact to the model's inversion |
| vector | exact | `mapping-position-dependent` | the same |
| segment | exact | exact | path within the chord tolerance, `straight` false |
| line | exact | exact | `mapping-nonlinear` |
| circle, ellipse | exact ellipse | exact ellipse | outline only |
| polygon, region | vertices | vertices; straight edges stay straight | edges subdivided to the tolerance |
| pose | exact under a similarity | linearised at the position, `exact` false | the same |
| image, mask, labels | `std.image.warp` | | |

*Map Circle* maps the circle that was fitted. Mapping the edge points and
fitting them again (`std.mapping.map_points`, then a fit) is another
operation; under perspective only the second gives the centre of a physical
circle without knowing that it was one. The image of a circle's centre is
not the centre of its image.

## Resampling

`std.image.warp` fills a grid (size, origin, units per pixel) in the new
frame. For every result pixel the source position is computed once and kept
in a table.

- Outputs: the image, in the new frame, with its sampling as calibration
  when that frame is physical; and **Valid Pixels**, 255 where the result
  shows the source. Use the mask, not the fill value.
- Bilinear or nearest. A label map (gray32s) is resampled with nearest only
  (`unsupported-interpolation` otherwise). A float field gets NaN where
  there is no source.
- The result is an acquisition of its own: linked views relate two images by
  an affine map, which does not exist here.
- Finer sampling adds pixels, not resolution, and interpolation smooths: to
  measure, mapping the points found in the raw image is usually better.

Tables are reused. The cache holds at most 256 MiB, drops the least recently
used, and its key has every parameter of the mapping bit for bit, its
region, unit and calibration (identity, version, checksum), the grid, and
the size, frame and placement of the source. A mapping that gives no
fingerprint is not cached. `std.image.remap_table` and `std.image.remap`
make the table explicit; a table refuses an image of another size or
placement (`remap-mismatch`).

## Polar

`std.mapping.polar` unrolls rings: x along the angle, y along the radius, or
its logarithm. Angles go from the x axis towards the y axis, clockwise on
screen in an image. The seam lies at the start angle: a position just before
it maps to the last column. The centre has no angle (`mapping-singular`).
Positions found in the unrolled image go back through
`std.mapping.invert`.

## Uncertainty

A mapping may say how uncertain it is. `sources` counts its independent
sources and `perturbed` gives the mapping with each moved by a number of
standard deviations; measurements carry that to their result
([calibration.md](calibration.md#uncertainty)). `not_evaluated` names
sources known to exist without a size, such as the dimensions of a target
nobody measured. Inverse and composed mappings pass all three on.

`MappingValue::of` gives the mapping of any value that converts to one, in
the host as well as in a node.

## A model of your own

Implement `PlaneMapping` (`info`, `map`, `unmap`; `jacobian`, `matrix`,
`fingerprint`, `sources`, `perturbed` and `not_evaluated` have defaults) and return `MappingValue::new(model)
.into_value()` from a node whose output is `std.mapping`. Every node above
then works with it.
