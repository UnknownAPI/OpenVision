# Milestone 7 — Calibration and Precision Metrology

Specification as given by the project owner on 2026-12-12, recorded with
its structure and every requirement kept; wording is condensed where the
brief repeated itself. The 100 acceptance criteria (section 84 of the
brief) are the owner's, verbatim. Section 14 is the implementer's design
direction, binding once the ADRs it names are accepted. Status lives in
[../roadmap.md](../roadmap.md), never here. Where M7 starts:
[../m7-baseline.md](../m7-baseline.md).

## 1. Mission (brief §1–§4)

Professional camera calibration, physical coordinate transformations and
precision metrology: not merely pixels to millimetres, but a coherent
architecture in which engineers model camera and lens geometry, establish
physical coordinate systems, correct distortion and perspective, calibrate
measurement planes, transform image features into physical coordinates,
measure, judge calibration quality, estimate uncertainty, apply explicit
decision rules, manage persistent calibration resources, validate on
independent observations, combine all this with classical vision and deep
learning, and reach it through the desktop, CLI, MCP and public SDK.
Future camera acquisition (M12), robotics (M13), multi-camera and 3D (M18)
must stay possible.

**Invariants.** The engine stays independent of OpenCV and of inference
runtimes. Calibration algorithms may be optional extension packages; core
spatial representations are backend-independent. Built-in and independent
extensions use the same public contracts. Values stay strongly typed and
quantities keep their dimension. Images are immutable and shared. Frames
and mappings are explicit. Dynamic fixtures are not optical calibration.
Overlays are not pixels. CLI, desktop and MCP share services. Persistent
resources have identities, versions and integrity checks. Existing
workflows stay compatible; missing optional capabilities preserve the
workflow. Validity is not the inspection outcome. No LLM in production.

Not allowed: a separate calibration execution engine; calibration
algorithms hardcoded in the engine; physical measurements as plain numbers
with a display unit; physical sizes inferred without a calibration or a
declared measurement model.

**Increments.** A numerics and matrices; B calibration and spatial
architecture; C targets and detection; D planar calibration; E intrinsics;
F extrinsics and physical frames; G rectification and remapping; H physical
geometry and measurements; I uncertainty and decisions; J resources and
desktop workspace; K CLI, MCP, extension; L demonstrations; M benchmarks,
verification, acceptance. Each is verified on its own.

## 2. Numerical and spatial foundations (Part I, §5–§11)

- **M6 deferrals (§5).** 17 (matrix type, further pixel formats), 20
  (covariance, reductions, matrix algebra), 22 (large kernels, guided,
  Gabor, non-local means where applicable), 26 (remap, polar), 29 (blob
  measurements in physical units) are reviewed against their original
  text and implemented. An interface alone does not complete one; a real
  gap is documented and needs a further approval.
- **Matrices (§6).** A strongly typed matrix, possibly sharing tensor
  storage, with its own semantics: dimensions, element types, row- and
  column-major layouts, contiguous storage, views, explicit conversions
  to and from tensors and transforms. Operations: construction, identity,
  diagonal, transpose, add, subtract, scale, multiply, matrix-vector,
  determinant, inverse, trace, norms, rank, condition number, covariance,
  least squares, linear solve, pseudoinverse, eigen, SVD, QR, Cholesky.
  Use a maintained library; solve rather than invert; Float64 for
  estimation. Structured errors for singular, wrong size, rank deficient,
  ill-conditioned, non-finite, unsupported: never a plausible zero matrix.
  Checked against independent references.
- **Statistics (§7).** Sum, mean, median, variance, standard deviation,
  covariance, correlation, weighted statistics, quantiles, residual
  statistics, RMS, mean absolute error, robust location and scale, MAD.
  Population and sample are distinct, degrees of freedom defined, too few
  observations refused. Missing, invalid, NaN, infinite, zero and negative
  weights handled explicitly.
- **Quantities (§8).** Length, area, volume-related preparation, angle,
  time, ratios, uncertainties, physical coordinates; mm, µm, m, in, mm²,
  µm², degrees, radians. Pixels are never lengths. Unit-aware arithmetic,
  comparison, tolerance, conversion, formatting and extraction in a named
  unit. A display unit never changes the quantity.
- **Frames (§9).** Extend the frame system. Distinguish raw, cropped,
  resized, distorted, undistorted, normalised-camera, rectified, camera,
  measurement-plane, world, component-fixture and later robot coordinates;
  define identity, dimension, units, axes, origin, orientation, parent,
  validity and provenance. Static definitions, run-time frames, calibration
  resources and component poses stay distinct. No AI-specific coordinates.
- **Mappings (§10).** Translation, rigid, similarity, anisotropic, affine,
  projective, camera projection, lens distortion and its inverse,
  ray-plane intersection, composition. Linear, projective and nonlinear
  stay distinct. Each defines forward, inverse, composition, validity
  domain, invertibility, singularities, conditioning and local Jacobian.
  An extensible contract for later models; existing frames unbroken.
- **Geometry under mappings (§11).** Points, vectors, lines, segments,
  circles, ellipses, rectangles, rotated rectangles, polygons, polylines,
  poses, boxes, contours, masks, label maps, scalar fields: an exact
  result, another type, an approximation of stated tolerance, or an
  explicit refusal. Transformed geometry is not refitted geometry.

## 3. Calibration targets (Part II, §12–§17)

- **Target resources (§12)** with identity, name, version, type, feature
  coordinates and identities, units, spacing, dimensions, marker ids,
  orientation conventions, manufacturing specification, nominal and
  certified dimensions, reference uncertainty, material, provenance,
  documentation and integrity. Types: point correspondences,
  known distances, checkerboards, symmetric and asymmetric circle grids,
  ChArUco, ArUco where appropriate, extension-defined. Nominal and
  certified coordinates are distinct; no invented accuracy.
- **Generation (§13).** Checkerboards, circle grids, ChArUco where
  supported, point layouts: rows, columns, spacing, diameter, square and
  marker size, dictionary, margins, orientation, resolution, page. Suitable
  export formats; printing, paper, printer and flatness limits stated; a
  generated file's nominal size is not verified. Reproducible digital
  targets for tests.
- **Checkerboards (§14).** Board size and internal-corner convention,
  subpixel corners, flags, partial detection only where supported,
  diagnostics, deterministic order, orientation, visualisation. Verified
  under rotation, perspective, scale, blur, noise, lighting, borders,
  missing target and wrong dimensions. Classic and sector-based evaluated.
- **Circle grids (§15).** Symmetric and asymmetric, centres, ordering,
  orientation, diagnostics; the perspective bias of circle centres
  investigated and documented; synthetic and real images.
- **ChArUco and markers (§16).** Dictionaries, detection, ids, corner
  refinement, boards, partial observation, pose, diagnostics; availability
  of functions and bindings checked; inventory updated; not required for
  simple calibration.
- **Observations (§17)** tie image, size, camera profile, target and
  version, feature ids, image and target coordinates, optional weights and
  uncertainty, quality, inclusion state, metadata and notes. Corrections
  and exclusions are explicit and keep the original detection; a
  calibration can be recomputed from stored observations.

## 4. Calibration algorithms (Part III, §18–§26)

- **Scale (§18).** One or several known distances, separate x and y scale
  where justified, origin, orientation, weights. Scale, units, validity,
  residuals where possible, uncertainty, assumptions. A nominal, a fitted
  and an independently validated scale are distinct; one distance is not a
  camera calibration.
- **Similarity and affine (§19).** From correspondences; overdetermined,
  weighted, robust, outliers, deterministic sampling, residuals. Refuse
  too few, duplicate, degenerate, rank deficient, non-finite, singular and
  badly conditioned input.
- **Projective (§20).** Normalised, overdetermined and robust homography;
  forward, inverse, image and physical residuals, validity limits. Verified
  for distortion by perspective, rotated planes, non-square grids, noise,
  outliers, degenerate and near-singular cases. Planar assumption stated.
- **Intrinsic models (§21).** Focal length, principal point, image size,
  camera matrix, conventions, distortion, model identity, validity,
  parameter uncertainty. Pinhole, radial, tangential, rational where
  supported, fisheye where justified; the model is explicit. Telecentric
  and non-central stay possible; an initial orthographic approximation
  where justified, never called a telecentric calibration.
- **Intrinsic estimation (§22).** Model, fixed parameters, initial values,
  aspect and principal-point constraints, termination, observation choice,
  robustness. Matrix, distortion, per-view pose, residuals, per-view error,
  RMS, status, conditioning, parameter uncertainty where justified. A low
  RMS is not proof.
- **Acquisition quality (§23).** Views, coverage, distribution, scale,
  angle and distance variation, borders, localisation quality, blur,
  repeated views, observability, conditioning; a coverage map; weak
  configurations named; no universal image count.
- **Residuals and outliers (§24).** Per feature x, y, magnitude, per view,
  overall, maximum, robust; physical error where meaningful; residual
  vectors; explicit exclusion of features and views with reasons; automatic
  rejection documented; fitting residuals distinct from validation errors.
- **Extrinsics (§25).** Camera, target, plane and world; PnP, planar pose,
  refinement, ambiguity; rotation, translation, convention, handedness,
  units, residuals, validity, alternative solutions. Hand-eye is M13,
  stereo is M18.
- **Rays and planes (§26).** Image to normalised to ray, undistorted points,
  ray-plane intersection, projection. Refuse parallel rays, near-singular
  intersections, points behind the camera, invalid distortion inversion,
  points outside the domain, non-finite results.

## 5. Rectification and remapping (Part IV, §27–§31)

- **Undistortion (§27).** Output size, new camera matrix, field of view,
  cropping, border, interpolation, valid-pixel mask, new frame, provenance.
  Points can be undistorted without resampling the image.
- **Remap (§28).** Explicit direction, output grid, validity mask,
  interpolation, border, reuse; cached by exact calibration version, sizes,
  frame, interpolation and parameters; never an incompatible map. Map
  creation and application benchmarked apart.
- **Plane rectification (§29).** Physical bounds, origin, orientation,
  sampling, size, interpolation, mask. Sampling is not resolution or
  accuracy.
- **Polar (§30).** Polar, log-polar where justified; centre, radius and
  angle range, sampling, interpolation, inverse; angle convention and
  wraparound; industrial examples; mapping kept.
- **Interpolation (§31).** Policies for continuous images, masks, label
  maps (never averaged), anomaly and probability maps. Out-of-domain pixels
  are never valid because the fill is zero.

## 6. Physical geometry and measurements (Part V, §32–§39)

- **Features (§32).** Points, subpixel edges, keypoints, matches, poses,
  caliper edges, centroids, contours, AI geometry mapped with source image,
  frame, calibration and version, method, plane, validity. AI positions are
  not assumed metrological.
- **Lengths (§33).** Point-point, point-line, parallel lines, segment,
  width, gap, spacing, centre-centre, contour length, by mapping geometry,
  not by a global factor; curves integrated or approximated with reason.
- **Circles and ellipses (§34)** with Find Circle/Ellipse, robust fits,
  calipers, edge points: centre, radius, diameter, axes, orientation,
  residuals, validity. Transforming a fitted circle and refitting mapped
  points are distinct.
- **Lines, rectangles, angles (§35):** position, orientation, width,
  height, sides, angles, parallelism and perpendicularity indicators. Not
  formal GD&T; extensible towards it.
- **Blobs and regions (§36):** area, centroid, bounds, equivalent diameter,
  perimeter, orientation, distances, spacing; nonuniform mappings by
  determinants, mapped cells, boundary or Jacobian integration with stated
  tolerance.
- **Area semantics (§37).** The six areas of docs/segmentation.md stay
  distinct; a cell-boundary area beside `contour_area`; perimeters
  likewise; small, thin, diagonal, concave, holed, scaled, low-resolution
  and nonuniform cases; no malformed geometry.
- **Fixtures (§38).** Localise in the image, map to the plane, pose in the
  plane, physical fixture, fixture-relative regions, measure; physical ROIs
  mapped into the image; outside the domain refused.
- **Strategies (§39).** Rectify then measure; measure then map; physical
  region mapped into the image: compared in accuracy, bias, repeatability,
  interpolation, time and memory.

## 7. Quality and uncertainty (Part VI, §40–§46)

- **Results (§40)** name measurand, quantity, unit, calibration, method,
  geometry, frames, validity, quality, residuals, optional uncertainty,
  failure and provenance. Valid, invalid, unavailable, outside calibration
  validity, unknown uncertainty, out of tolerance and indeterminate are
  distinct. Never a zero for a missing feature.
- **Fundamentals (§41).** Error, bias, standard deviation, repeatability,
  standard, combined and expanded uncertainty, coverage factor and
  probability, tolerance and residual are distinct. Current JCGM documents
  checked before any standards claim. Reprojection RMS is not the
  uncertainty; no compliance claim.
- **Sources (§42)** and a **budget**: target, localisation, parameters,
  residuals, lens model, sampling, algorithm, reference instrument, working
  distance, temperature, positioning, environment, user-defined. Each names
  source, method (evaluated or assumed), distribution, standard
  uncertainty, sensitivity, correlation, provenance. Unknown stays unknown.
- **Propagation (§43).** Analytical, Jacobian, covariance, correlated,
  root-sum-square where independent, expanded, Monte Carlo with recorded
  seeds and budgets. Where linearisation holds is defined. Verified against
  analytical references.
- **Repeatability and references (§44).** Repeats of an image and of a
  part, reference values, mean, spread, deviation, bias, maximum error.
  Determinism, repeatability, part variation and reproducibility distinct.
- **Conformance (§45).** Nominal, limits, bilateral, unilateral,
  asymmetric, unit conversion, boundaries; simple, guard-banded and
  uncertainty-interval rules; indeterminate is not rejected and is mapped
  by the application.
- **Decision metadata (§46).** Rule identity, limits, guard bands,
  uncertainty treatment, boundaries, missing uncertainty, invalid
  measurements, outcome mapping; no risk claim from an interval alone; the
  reason is reported.

## 8. Calibration resources (Part VII, §47–§51)

- **Content (§47):** identity, version, description, method, camera,
  intrinsics, distortion, extrinsics, plane, mappings, image size, camera
  profile, target, observations, configuration, residuals, validation,
  domain, uncertainty, creation, software, integrity, provenance. Target,
  observations, model, validation observations, report and remap cache are
  separate. No large images or binaries in metadata or workflows.
- **Versions (§48).** Workflows name an exact version; never silently the
  newest. Import, export, inspect, duplicate, recalibrate, upgrade,
  validate, compare, history.
- **Compatibility (§49):** size, crop, binning, orientation, camera, lens,
  focal and focus setting, working distance, plane, region, known image
  maps. Crops and resizes with known maps are supported; unknown stays
  unknown; no claim to detect a moved camera.
- **Domain (§50):** image and physical regions, plane assumption,
  out-of-domain detection, warnings, strict refusal, permitted
  extrapolation. A workflow demonstrates refusal.
- **Lifecycle (§51):** created, fitted, validated, incompatible,
  invalidated, missing, corrupted, recalibration recommended; fitted is not
  approved; dates and responsibility recorded; no invented expiry.

## 9. Calibration Studio (Part VIII, §52–§58)

- A workspace inside the desktop application reusing its architecture,
  with no operation that exists only in the frontend (§52).
- The authoring path (§53): target, physical dimensions, images, detection,
  correspondences, coverage, exclusion, model, estimation, residuals,
  distortion, validation on reserved views, measurement region, save,
  select in a workflow, measure, uncertainty and decision, reopen, reuse
  the exact version. Imported photographs; live capture later.
- Visualisation (§54): image, detected and expected points, ids, residual
  vectors, exclusions, reprojection, axes, physical grid, distortion,
  domain, rectified image, valid mask; linked views only through a mapping.
- Plots (§55): per-view error, residual distributions, spatial residuals,
  coverage, validation and measurement errors, uncertainty parts; from
  computed data, linked to observations.
- Calibration Manager (§56): create, import, inspect, compare, export,
  reference, dependencies, explicit replacement, missing and incompatible;
  reusing the M6.5 resource manager.
- Viewer measurements (§57): physical readout, distance, polyline, angle,
  circle, area, ROI, dimension overlays; without a valid calibration image
  values and a diagnostic. Viewer measurements are not workflow results.
- Measurement inspectors (§58): identity, value, unit, nominal, limits,
  fit quality, validity, calibration, uncertainties, rule, conformance,
  failure, highlighted geometry.

## 10. Programmatic interfaces (Part IX, §59–§62)

- **CLI (§59):** target creation and inspection, detection, observations,
  fitting, inspection, validation, import, export, transformation,
  measurement, benchmarking; existing JSON and exit-code rules.
- **MCP (§60):** the same for an agent, from discovery to diagnosing an
  incompatible calibration, with revisions, dry runs, structured errors,
  permissions, roots, budgets, cancellation and compact context.
- **Extensions (§61):** an independent extension contributes a target, an
  estimator and a measurement through public contracts, working in CLI,
  desktop, MCP, workflows and persistence.
- **OpenCV coverage (§62):** calib3d, aruco/objdetect, imgproc, photo;
  verified, classified, generated deterministically, exclusions explained.

## 11. Demonstrations (Part X, §63–§70)

A planar numerical; B intrinsic numerical; C a real target under a checked
licence with separate validation views; D physical precision inspection
with honest reference evidence; E calibrated AI defect measurement (no
assumed scale on VisA); F validity and refusal; G uncertainty-aware
decisions; and coordination with the independent showcase agent, whose
worktree is not touched and whose VisA results are preserved.

## 12. Verification, performance, future (Parts XI–XII, §71–§83)

Independent numerical references; synthetic robustness; physical
measurement at centre, corners, orientations, scales and perspectives;
resource tests; benchmarks at 640 × 480, 1920 × 1200 and 4096 × 3000 with
cold, warm, median, percentile, variance and memory; direct mapping against
rectification; every CI configuration; desktop end-to-end scenarios with
reviewed screenshots; MCP protocol tests. Compatible with M8 (studies,
references, operators), M8.5 (physical annotations), M9 (optimisation
targets), M9.5 (diagnosis), M10–M18.

## 13. Scope, documentation, working rules (§85–§89)

Out of scope beyond contracts: complete Gauge R&R, validation studies,
formal GD&T, datum management, camera acquisition and live capture,
hand-eye, stereo, multi-camera 3D, depth cameras, production governance,
equipment verification, GPU remapping, embedded assistant. No mandatory
fundamental is dropped for scope; every deferral needs approval. Work on
the existing branch and PR #8; no push to `main`, no force push, no branch
deletion, no merge without authorisation; M8 does not begin. Nothing
fabricated. The final report follows §88 (35 points) and keeps apart
synthetic accuracy, reprojection accuracy, independent physical accuracy,
calibration uncertainty, measurement uncertainty and suitability for
production.

## 14. Design direction (implementer's)

Decided in ADR 0062 (matrices and statistics), ADR 0063 (spatial mappings
and calibrations), ADR 0064 (calibration studio service) and ADR 0065
(uncertainty and conformance).

1. **`std.matrix`** is a structure around a two-dimensional `core.tensor`.
   The algebra is nalgebra's (Apache-2.0, pure Rust).
2. **A mapping contract in `ov-core`.** `PlaneMapping` (forward, inverse,
   Jacobian, domain, frames, unit, provenance) and the value that carries
   one. Transforms, homographies and calibrations convert to it; an
   extension can implement its own.
3. **`openvision.calibration`**, a new pure-Rust extension crate
   (`crates/ov-calib`, `ov-core` only): targets, observations, planar and
   camera calibration, rectification, physical measurements, uncertainty,
   conformance. Every type is a structure an independent extension can
   construct.
4. **`openvision.opencv`** adds OpenCV's detectors and cross-checks, with
   the same types.
5. **A studio service** (headless crate) runs detection, fitting and
   validation as ordinary workflows on the ordinary engine; detectors and
   estimators are found in the catalog by their signature, so extensions
   take part. CLI, MCP and desktop call it.

## 15. Mandatory acceptance criteria (§84, verbatim)


**Architecture and numerical foundations**

1. The central engine remains independent of OpenCV.
2. Calibration and spatial contracts are backend-independent.
3. Existing workflows remain compatible.
4. Optional calibration capabilities preserve unavailable workflow information.
5. Strongly typed matrix representations are available.
6. Matrix operations required for calibration are implemented.
7. Relevant stable numerical solvers and decompositions are available.
8. Covariance and relevant statistical operations are implemented.
9. Numerical degeneracy and non-finite inputs are handled explicitly.
10. Relevant M6 deferrals assigned to M7 are addressed.

**Physical quantities and spatial mappings**

11. Physical quantities retain dimensional semantics.
12. Pixel coordinates remain distinct from physical coordinates.
13. Explicit length and area unit conversion is supported.
14. Calibrated coordinate frames are supported.
15. Static calibration and runtime fixtures remain distinct.
16. Similarity and affine mappings are supported.
17. Projective mappings are supported.
18. Nonlinear optical mappings have coherent contracts.
19. Forward and inverse mapping validity is explicit.
20. Geometry transformation semantics are documented and tested.

**Calibration targets and observations**

21. Persistent calibration target resources are supported.
22. User-defined point correspondences are supported.
23. Checkerboard targets are supported.
24. Checkerboard detection and subpixel refinement are verified.
25. Symmetric circle-grid detection is verified.
26. Asymmetric circle-grid detection is verified.
27. Marker or ChArUco target support is verified.
28. Calibration observations preserve feature identities and provenance.
29. Observation exclusion and correction are explicit.
30. Calibration target and observation persistence are verified.

**Calibration estimation**

31. Scale calibration is implemented.
32. Similarity calibration is implemented.
33. Affine calibration is implemented.
34. Projective planar calibration is implemented.
35. Calibration degeneracy is detected.
36. Camera intrinsic parameters have typed representations.
37. Radial distortion modeling is implemented.
38. Tangential distortion modeling is implemented.
39. Camera intrinsic estimation is implemented.
40. Camera extrinsic estimation is implemented.
41. Appropriate alternative optical-model support or explicit extension contracts exist.
42. Pose ambiguity and invalid solutions are handled.
43. Per-view and per-feature residuals are available.
44. Calibration coverage diagnostics are available.
45. Independent calibration validation is supported.

**Image correction and remapping**

46. Image undistortion is implemented.
47. Direct point undistortion is implemented.
48. Explicit remapping resources are supported.
49. Reusable remapping caches are bounded and compatible.
50. Perspective rectification is implemented.
51. Physical rectified image sampling is explicit.
52. Polar transformations are implemented.
53. Categorical raster interpolation preserves labels.
54. Valid-pixel and out-of-domain behavior is explicit.
55. Spatial mappings remain correct after image correction.

**Physical measurements**

56. Calibrated point transformation is verified.
57. Physical distance measurements are implemented.
58. Physical width and gap measurements are implemented.
59. Physical circle and diameter measurements are implemented.
60. Physical ellipse measurements are implemented.
61. Physical line and angle measurements are implemented.
62. Appropriate physical rectangle measurements are implemented.
63. Physical blob and region area measurements are implemented.
64. Cell-boundary area semantics are available without breaking ADR 0061.
65. Nonuniform physical-area mappings are verified.
66. Calibrated geometry integrates with dynamic fixtures.
67. Classical and AI-derived features share calibrated spatial contracts.
68. Invalid measurements cannot produce apparently valid physical results.

**Uncertainty and metrological decisions**

69. Structured measurement-quality information is available.
70. Measurement uncertainty is distinct from calibration residual.
71. Explicit uncertainty components can be represented.
72. Appropriate covariance or uncertainty propagation is implemented.
73. Expanded uncertainty is represented with explicit coverage assumptions.
74. Unknown uncertainty remains explicit.
75. Relevant reference-comparison and repeatability operations exist.
76. Explicit tolerance and conformance decision policies are implemented.
77. Indeterminate conformance is distinct from invalid execution.
78. Calibration validity-domain refusal is implemented and verified.

**Resources and professional desktop**

79. Persistent versioned calibration resources are implemented.
80. Calibration compatibility and integrity checks are implemented.
81. Workflows reference exact calibration versions.
82. Calibration resources can be reused after restarting the application.
83. Desktop calibration authoring is functional.
84. Actual calibration target detection is accessible through the desktop.
85. Calibration residuals and coverage are visualized.
86. Calibration Manager functionality is verified.
87. Interactive calibrated measurement tools are functional.
88. Professional physical measurement inspectors are functional.

**Integration, demonstrations and final evidence**

89. CLI calibration functionality is verified.
90. MCP calibration engineering is verified through actual protocol tests.
91. A public calibration-related extension contribution is demonstrated.
92. Deterministic planar and intrinsic calibration examples are verified.
93. A real calibration-target example is independently validated where suitable data exists.
94. Physical precision inspection is demonstrated with accurately disclosed reference evidence.
95. Hybrid calibrated AI and classical measurement is demonstrated.
96. Calibration failure and uncertainty-aware conformance examples are verified.
97. Numerical accuracy, limitations and representative benchmarks are documented.
98. Existing and new required tests and desktop scenarios pass.
99. Required final CI jobs pass on the actual final branch head.
100. Roadmap, handoff, specifications, documentation, acceptance review and remote branch are current.
