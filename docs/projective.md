# Affine transforms, homographies, warps and spectra

Status: implemented in M6-D. Types and nodes in `crates/ov-std/src/projective.rs`
(pure Rust, no OpenCV); warps, colour spaces and the Fourier transform in
`crates/ov-opencv/src/{warp,channels,frequency}.rs` (OpenCV builds only).
Tests: `ov-std` `projective::tests`, `crates/ov-opencv/tests/imaging.rs`.

## Transform types

Three transform types map coordinates expressed in their `from` frame to
coordinates expressed in their `to` frame:

| Type | Mapping | Keeps | Typical source |
| --- | --- | --- | --- |
| `std.transform2d` | `p' = s·R(θ)·p + t` | angles, ratios of lengths | fixtures, part poses |
| `std.affine2d` | `x' = a·x + b·y + tx`, `y' = c·x + d·y + ty` | straight lines, parallels | affine registration, sheared or anisotropic scans |
| `std.homography` | `x' = (h00·x + h01·y + h02)/w`, `y' = (h10·x + h11·y + h12)/w`, `w = h20·x + h21·y + h22` | straight lines | a plane seen at an angle, homography registration |

Each converts implicitly to the next (`std.transform2d` → `std.affine2d` →
`std.homography`), so a node that takes a homography takes the others too.
The other direction is explicit: `std.affine2d.to_transform` gives the
similarity an affine transform is, within a tolerance, or fails with
`not-a-similarity`; a fixture is built from that similarity.

A homography is stored normalised: `h22 = 1` when `h22` is not close to 0,
otherwise unit Frobenius norm. A point with `w ≤ 0` is behind the
projection; mapping it fails with `invalid-geometry` instead of returning
the mirrored position the formula would give.

`std.homography.from_points` and `std.affine2d.from_points` compute the
exact transform from four (three) point pairs in Rust: the points are
shifted and scaled to unit spread before an 8×8 (6×6) linear solve with
partial pivoting. Three collinear points give `degenerate-transform`.
OpenCV's `getPerspectiveTransform`/`getAffineTransform` are therefore not
wrapped (`coverage.json`: excluded, with this reason). Least-squares and
robust estimation from many correspondences is registration (M6-F).

## Warps

`opencv.imgproc.warp_affine` and `warp_perspective` take an image and a
transform from the image's frame to a target frame (`frame-mismatch`
otherwise). The result is a grid in the target frame: pixel (0, 0) starts
at Origin, each pixel is Pixel Size target units. The adapter builds the
inverse map

```text
OpenCV dst index → +½ → result pixel → (origin, pixel size) → target frame
  → transform⁻¹ → image frame → image to_frame⁻¹ → image pixel → −½ → OpenCV src index
```

and calls OpenCV with `WARP_INVERSE_MAP`, so pixel centres (OpenVision
`i + ½`, OpenCV `i`) are handled once, in the matrix.

Spatial metadata:

- **Affine** (or a homography whose perspective row vanishes): the result
  keeps the image's source and gets `to_source` = the composed affine map,
  so linked views, overlays and measurements relate it to the image.
- **Projective**: no affine map relates the two pixel grids. The result is
  placed in the target frame and is a new acquisition (its own source);
  output `affine_mapping` is false. Geometry is mapped between the two with
  the homography (`std.homography.map_point` / `map_polygon`).
- The calibration is not carried over: it describes the image's frame.

Interpolation (nearest, linear, cubic) and border (constant with a value,
replicate, reflect, reflect 101) are explicit inputs. Masks stay 0/255 only
with nearest; label images (gray32s) are not accepted by the warps.

## Channels and colour spaces

OpenVision has no BGR, HSV or Lab pixel format. Split Channels gives gray8
planes red first; Merge Channels builds rgb8 (rgba8 with alpha) in port
order, so a reorder is a visible rewiring, never an implicit swap. Colour
spaces other than RGB are one gray32f field per channel, computed by OpenCV
on 0–1 floats (never its 8-bit variants, which halve the hue and quantise
Lab):

| Node | Channels and ranges |
| --- | --- |
| `rgb_to_hsv` | hue 0–360° (0 for grays), saturation 0–1, value 0–1 |
| `rgb_to_hls` | hue 0–360°, lightness 0–1, saturation 0–1 |
| `rgb_to_lab` | L* 0–100, a* about −86–98, b* about −108–95 (sRGB, D65) |
| `rgb_to_ycrcb` | Y 0–1 (BT.601), Cr and Cb 0–1 (0.5 neutral) |

The reverse nodes take the three fields (one size and placement) and round
and saturate to rgb8. Round trips are exact for HSV and within 1 for Lab,
HLS and YCrCb on the test colours.

## Fourier transform

A complex spectrum is two gray32f fields, real and imaginary. Spectra are
in the frame `frequency`: their coordinates are frequency indices in cycles
per image, with the zero frequency at (0, 0) — at pixel (⌊w/2⌋, ⌊h/2⌋)
when Centred (the default), at pixel (0, 0) otherwise. A spectrum is its
own acquisition (not the image's), its two parts share one source.
Normalized divides the forward transform by the pixel count (the zero
frequency is then the mean); the inverse must be told the same. Spectrum
Magnitude is the explicit display step (ln(1 + |F|) by default); nothing
converts a spectrum to 8 bits. The inverse returns the real part and the
imaginary residual (≈ 0 for the spectrum of a real image), placed like an
optional Like image.

Frequency Filter applies a Gaussian gain `exp(−f²/2σ²)` (low pass) or its
complement (high pass), f in cycles per pixel and σ the Cutoff; the image
is treated as periodic. Its result is a gray32f field in the image's frame.

## Gradients

Gradient Magnitude and Gradient Direction (generated, `nodes.json`) compute
two first derivatives (Sobel 3, 5, 7 or Scharr) and OpenCV's `magnitude` or
`phase`. The kernel's gain is not divided out (Sobel 3×3: 8, Scharr: 32 per
unit slope; tested on ramps). Direction is in degrees 0–360 from +x towards
+y: clockwise on screen. Both are gray32f fields; display them through a
heat map or Normalize Range.
