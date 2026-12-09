# Milestone 6 — comprehensive computer vision and industrial inspection tools

Specification as given by the project owner on 2026-12-09, recorded here
with its structure and every requirement kept; wording is condensed where
the brief repeated itself. The acceptance criteria (section 13) are the
owner's, verbatim. Status lives in [../roadmap.md](../roadmap.md), never
here.

## 1. Objective

Establish a comprehensive classical computer vision ecosystem: an
extensible architecture able to expose most relevant OpenCV and OpenCV
contrib functionality, complemented by professional industrial vision
tools comparable in purpose to traditional industrial vision software. Not
a small collection of popular OpenCV functions, and not merely a wrapper.

Objectives: (1) optional OpenCV integration; (2) cross-platform OpenCV
packaging; (3) efficient image and matrix interoperability; (4) a
comprehensive OpenCV API inventory; (5) automatic or semi-automatic node
generation; (6) broad image-processing operations; (7) classical
segmentation; (8) blob analysis; (9) contour processing; (10) feature
detection and matching; (11) image registration; (12) industrial pattern
matching; (13) subpixel edge detection; (14) professional caliper tools;
(15) robust geometric fitting; (16) circle, line and ellipse inspection;
(17) reference-image comparison; (18) surface defect inspection; (19)
barcode and identification tools; (20) structured diagnostics and
visualisation; (21) dataset-driven algorithm verification; (22) performance
benchmarking; (23) AI-agent accessibility; (24) extension SDK proof.

## 2. Preconditions

Before M6 starts, M5 is verified against its acceptance criteria (not
assumed done because a prompt requested it), and PR #4 is merged only if
all required CI checks pass on its head, the required M5 criteria are
satisfied, no correctness or data-loss issue is open, every deferral was
explicitly approved and the PR contains only intended changes. Then main is
synchronised and a dedicated M6 feature branch created. The M6 PR is not
merged without explicit authorisation.

## 3. Architectural invariants

All existing principles hold (CLAUDE.md). In particular: the engine stays
independent of OpenCV; OpenCV is an optional extension or capability
package; ordinary mathematical workflows do not require it; built-in and
third-party nodes use the same public registration contracts; runtime
values stay strongly typed; images stay immutable and shared; coordinate
frames stay explicit; physical measurements require calibration; spatial
transformations keep their documented meaning; overlays stay separate from
pixels unless explicitly rendered; execution is independent of the
frontend; CLI, desktop and MCP use the same services; identifiers are
independent of labels; existing workflows stay compatible; outcomes are not
restricted to pass/fail; every semantic capability is programmatically
accessible; production needs no AI agent and no internet. No
OpenCV-specific exceptions in the central engine.

## 4. OpenCV integration

- **Strategy.** Evaluate maintained Rust bindings and native build options
  against authoritative documentation (versions, compatibility, licences,
  platforms). Compare Rust bindings, a narrow C/C++ layer, native extension
  packaging, system-installed, bundled and module-specific builds; choose
  the smallest coherent solution that supports broad future coverage.
  Document the OpenCV version, binding version, native requirements,
  operating systems, architectures, reproducibility, module availability,
  runtime library discovery, licensing, upgrade and packaging strategy and
  known limitations. Do not couple the public type system to binding types;
  no raw pointers or native objects as persistent workflow values; stateful
  native resources are typed resource handles.
- **Optional dependency.** A build and capability model for core-only,
  standard classical vision, OpenCV, selected contrib modules, future GPU
  and future minimal runtime builds. A missing backend gives a useful
  diagnostic; workflows referencing unavailable nodes stay recoverable
  (never silently deleted or replaced). Availability is exposed through
  extension metadata, node discovery, CLI, MCP and desktop. Headless tests
  run without OpenCV or Tauri. Document enabling OpenCV for developers and
  users; reproducible CI steps where practical; one platform building is no
  proof of portability.
- **Coverage inventory.** Machine-readable, per selected OpenCV version,
  over core, imgproc, imgcodecs, features2d, flann, photo, objdetect,
  calib3d, video, videoio, ml, dnn, ximgproc, xfeatures2d, shape,
  tracking, bgsegm, barcode/fiducial modules and other useful contrib
  modules, plus future GPU, stereo, RGB-D, structured-light and 3D (module
  names verified against the release). Per API family or operation:
  upstream module, identity, version, OpenVision node, supported parameter
  combinations, strategy, platforms, native capabilities, tests,
  documentation, status (supported, generated, custom adapter, partial,
  planned, platform-specific, unavailable, excluded) and reason. Unique
  operations are distinguished from overloads; statistics are not inflated.
  A developer coverage report; a sustainable process as OpenCV evolves.
- **Node generation.** From binding metadata, native declarations, Rust
  signatures, curated parameter specifications and explicit adapter
  definitions: node definitions, ports, type mappings, defaults, enums,
  constraints, categories, documentation, adapters, registration, test
  foundations and coverage metadata. Human-maintained overrides; special
  treatment for overloads, optional outputs, in-place mutation, multiple
  returns, stateful algorithms, native resources, callbacks, pointers,
  image lists, variable-sized results, special matrices, random seeds.
  Nothing unsafe or meaningless generated because a signature parses.
  Deterministic, never edited by hand, regeneration checked in CI, generated
  tests with real behaviour checks.

## 5. Images, matrices and space

- **Interoperability.** Pixel formats, channels and order, integer and
  float depths, stride, contiguous and non-contiguous storage, region
  views, read-only inputs, output allocation, lifetimes. Review existing
  image types first. Targets: Gray8, Gray16, signed where justified,
  Float32, Float64 where justified, RGB, BGR, RGBA, multichannel, binary
  masks, label images, scalar fields. Images, numerical matrices, masks,
  label maps, scalar fields, descriptors and future tensors are distinct.
  Explicit conversions; never silently normalise, clamp, truncate or
  reorder channels. Borrow or share buffers where safe; a private mutable
  copy where OpenCV needs one; never mutate a shared image. Document and
  measure which paths are zero-copy.
- **Spatial metadata.** Every image node declares its spatial behaviour:
  preserving (blur, threshold, colour, morphology, contrast), transforming
  (crop, resize, rotate, flip, affine, perspective, remap: correct new
  mappings), or result-producing (contours, features, components, Hough,
  matching: geometry in the source frame, never anonymous). Pixel-centre
  conventions; mapping back through chains validated; linked views and
  fixture-aware overlays supported.

## 6. Operations

- **Core:** add, subtract, multiply, divide, absdiff, weighted add, min,
  max, scale, offset, saturation, normalisation; and, or, xor, not, masked;
  sum, mean, standard deviation, min/max and locations, non-zero count,
  norms, covariance, reduction, channel statistics; transpose, matrix
  multiply, determinant, inverse, linear solve, eigenvalues, SVD — with
  typed numerical values, without duplicating generic arithmetic.
- **Colour and intensity:** RGB/BGR, gray, HSV, HLS, Lab, Luv, YUV, Bayer,
  split, merge, extract, replace channels, colour range, brightness,
  contrast, gamma, histogram equalisation, CLAHE, normalisation, LUTs,
  white balance, colour distance; conventions, ranges and precision
  documented.
- **Filtering:** box, Gaussian, median, bilateral, guided, custom and
  separable convolution, sharpening, unsharp mask, Gabor, non-local means,
  background estimation, illumination correction, local contrast, noise
  reduction, pyramids; kernel size, sigma, border, anchor, depth,
  normalisation, iterations; kernel validation; ROI behaviour defined.
- **Threshold and morphology:** binary, inverse, truncate, to zero, Otsu,
  triangle, adaptive mean/Gaussian, range, multichannel, masked; erode,
  dilate, open, close, gradient, top/black hat, hit-or-miss, custom
  structuring elements and anchors, thinning.
- **Gradients and frequency:** Sobel, Scharr, Laplacian, Canny,
  derivatives, magnitude, direction, directional, NMS, distance transform,
  DFT/IDFT, DCT/IDCT, frequency filtering, phase correlation; signed and
  float outputs never silently turned into 8-bit; explicit visualisation.
- **Transformations:** resize, crop, rotate, flip, transpose, affine,
  perspective, remap, borders, pyramids, polar; nearest, linear, cubic,
  area …; masks and labels never interpolated into new classes; direction
  validated; frames integrated (camera calibration and distortion are M7).
- **Segmentation:** threshold, colour, connected components, flood fill,
  watershed, GrabCut, distance-transform, region growing, morphological;
  typed masks, label images, regions, statistics, contours, bounding
  geometry, diagnostics; raster overlays; representations shared with
  future ONNX segmentation.
- **Blob analysis:** area, centroid, bounding and rotated rectangle,
  perimeter, width, height, orientation, aspect ratio, circularity, hull
  area, solidity, extent, equivalent diameter, holes, intensity statistics;
  formulas and degenerate cases defined; filters (area, position, shape,
  aspect, circularity, orientation, intensity, border contact);
  deterministic ordering; typed blobs usable by later functions, fixtures,
  ROIs and logic; overlays; filtered-out blobs inspectable.
- **Contours:** extraction, hierarchy, external/internal, approximation,
  hull, convexity defects, moments, Hu moments, shape comparison,
  point-in-contour, min-area rectangle, enclosing circle, ellipse and line
  fitting; efficient for large contours (compact storage only with measured
  justification); frame identity; ordering, orientation, closure and
  approximation documented.
- **Features:** Harris, Shi-Tomasi, FAST, SIFT, ORB, AKAZE, BRISK and
  others; positions, scale, orientation, response, octave, descriptor
  resources, masks, limits, filtering; brute force, kNN, FLANN, ratio test,
  cross-check, geometric verification, outlier rejection; structured
  matches; overlays; licences reviewed, restricted components not enabled
  by default.
- **Registration:** translation, rotation, similarity, affine, homography,
  phase correlation, feature-based, robust, ECC; transformation, validity,
  matches, inliers, ratio, residuals, quality; degeneracy and stability
  checked; thresholds configurable; integrated with fixtures and frames.

## 7. Industrial tools

- **Pattern matching:** intensity-based (normalised correlation, score
  methods, search regions, multiple matches, NMS, subpixel peaks),
  rotation- and scale-aware (ranges, resolution, coarse-to-fine, pyramids,
  limits), and an initial geometric/edge-based matcher where justified
  (gradient models, orientation, occlusion, contrast, clutter, pose,
  multiple instances; no commercial-grade claims without evaluation).
  Pattern model resources with identity, version, source, training ROI,
  origin, frame, algorithm, training and search parameters, compatibility,
  checksum, documentation; preparation separate from matching, never
  rebuilt unchanged. Typed results (position, orientation, scale, pose,
  score — not a probability —, validity, geometry, transform, rank,
  diagnostics), multiple matches, directly usable as a dynamic fixture.
  Desktop authoring (reference image, training region, origin, parameters,
  prepare, search region, search parameters, run, inspect candidates,
  save/reuse) through existing ROI tools, resources and contribution
  contracts.
- **Calipers:** oriented region, direction, projection width, sampling,
  smoothing, gradient, polarity (dark→light, light→dark, either), contrast,
  threshold, expected count, selection (first, last, strongest, closest to
  expected, all — each defined), subpixel, borders, multiple candidates;
  profiles (sampled, filtered, gradient), candidates, accepted edges,
  contrast, polarity, quality, failure reasons; geometry and structured
  results, integrated with the M5 profile viewer.
- **Edge pairs:** width, gap, bead, thickness, slot; polarity sequence,
  min/max/nominal separation, pairing, contrast, ranking, missing-edge
  behaviour (never a valid zero width); units and calibration.
- **Subpixel localisation:** quadratic peak, gradient interpolation,
  centroid, model-based where justified; verified on synthetic data with
  known fractional ground truth for bias, repeatability, error, blur,
  noise, contrast and borders; assumptions and limits documented.
- **Robust fitting:** lines, circles, ellipses, more; least squares,
  weighted, robust, RANSAC, minimum samples, degeneracy, residual
  thresholds; geometry, validity, counts, residuals, RMS, max, quality;
  never valid geometry from insufficient input; accepted/rejected points
  for overlays; deterministic with a seed.
- **Find Line / Find Circle:** multiple calipers (radial for circles) and
  robust fitting; counts, spacing, direction, polarity, contrast,
  selection, minimum valid calipers, angular range and coverage, arcs with
  sufficient support; results with geometry, validity, points, statistics;
  overlays of regions, accepted/rejected points, fit and residuals;
  fixture-relative regions. Uncertainty is M7.
- **Further tools (representative subset in M6):** find rectangle, gap
  measurement, bead inspection, surface inspection, golden-image
  comparison, presence inspection — from reusable operations, without new
  execution mechanisms; roadmap entries for more sophisticated versions.
- **Code reading:** QR, 1D barcodes, Data Matrix and others via OpenCV or
  other open-source libraries; content, symbology, position, orientation,
  corners, validity, multiple codes, diagnostics; no claims for untested
  symbologies. Deep-learning OCR is M6.5 or an extension.

## 8. Engineering integration

- **Parameters:** names, descriptions, defaults, ranges, units, enums,
  advanced groups, dependent constraints, examples, unsupported
  combinations, runtime bindings (constant, connection, input, variable,
  expression). Approachable defaults, advanced controls available.
  Specialised editors (kernel, structuring element, pattern model, caliper,
  colour threshold, candidates) only where justified, through public
  contribution mechanisms.
- **Diagnostics:** filtered images, masks, labels, heatmaps, candidates,
  rejections, profiles, match candidates, residuals, inliers/outliers,
  search regions, transforms, quality — integrated with viewer, layers,
  debugger, datasets, traces, CLI and MCP; explicit collection policies so
  production skips them; semantic results distinct from debug information.
- **Outcomes:** the M5 outcome architecture is kept; tools return findings,
  geometry, measurements and validity; workflows may return
  `List<PartInspectionResult>` (identity, fixture, pose, outcome, findings,
  measurements, actions, overlays); unknown stays distinct from failure; no
  routing in general algorithms.
- **Extensibility:** third parties contribute nodes, numerical types,
  formats, geometry operations, pattern model types and matchers, edge
  detectors, fitting, descriptors, segmentation, inspectors, overlays,
  diagnostics and agent tools; an independent extension receives an image,
  runs a custom operation, returns typed geometry or images with spatial
  metadata and overlays, takes part in a reusable function, runs in CLI and
  desktop, is discovered over MCP and is tested and benchmarked — with no
  extension-specific engine change.
- **Agents:** every vision node discoverable over MCP with purpose, inputs,
  outputs, parameters, formats, ranges, spatial behaviour, failure modes,
  resources and examples; deterministic search filtered by family, input
  and output type, capability, backend, extension and spatial behaviour,
  without returning the whole registry; agents build complete inspections
  through semantic patches and transactions; MCP tests of discovery,
  creation, execution and result inspection; no LLM provider dependency.
- **Datasets:** synthetic deterministic reference datasets (translation,
  rotation, scale, illumination, noise, blur, occlusion, missing parts,
  contamination, defects, geometric deviations) with ground truth, clearly
  distinguished from real-world validation; suitably licensed real images
  where appropriate; ground truth kept apart from predictions. Annotation,
  dataset versioning and scientific validation are M8.

## 9. Reliability, performance, resources, runtime

- **Numerics:** precision, saturation, signed gradients, NaN/∞,
  degenerate geometry, instability, borders, stride, channel order, mask
  interpolation, empty inputs, insufficient matches or edges, ambiguity,
  invalid calibration, transform direction, randomness, exhaustion; stable
  codes such as `pattern-not-found`, `pattern-ambiguous`,
  `insufficient-matches`, `insufficient-edges`,
  `insufficient-angular-coverage`, `degenerate-fit`,
  `unsupported-image-format`, `invalid-kernel`, `incompatible-frame`;
  expected algorithm failures distinct from internal ones; never a
  plausible zero for a failure.
- **Performance:** conversion, interop, borrowing, allocation, copying,
  filtering, morphology, components, contours, template matching,
  features, registration, calipers, fitting, overlays, rasters, complete
  workflows; at 640×480, 1920×1200, 4096×3000 and larger; initialisation,
  preparation, first and warm runs, native time, adapter overhead,
  diagnostics, transport, rendering; comparison with direct OpenCV calls
  (overhead measured, never claimed zero); OpenCV threading reviewed with
  graph scheduling in mind, no oversubscription, no global changes during
  unrelated nodes, determinism where required.
- **Resources:** prepared models, descriptors, native instances,
  temporaries, buffers, intermediates released after runs, cancellation and
  failures; bounded caches; no indefinite retention across loops or
  samples; cooperative cancellation and budgets; blocking native calls
  documented as not interruptible (isolated workers are future work).
- **Runtime compatibility:** preparation separate from execution,
  versioned packaged model resources, only needed modules where feasible,
  diagnostics omissible by policy, no desktop or GUI dependency, explicit
  resource dependencies, discoverable CPU and future accelerated backends —
  without building the runtime compiler.

## 10. Demonstration

`examples/industrial-inspection`: generated or suitably licensed images of
components with holes, edges, slots, contamination, permanent defects,
positional and rotational variation. It loads a reference, prepares a
pattern model, localises, creates a dynamic fixture, defines
fixture-relative regions, detects features, uses calipers, fits a circle
and a line, measures dimensions, detects surface anomalies classically,
creates masks and defect regions, produces vector and raster overlays,
evaluates inspection logic, returns structured non-binary outcomes, runs a
reference dataset, inspects failures, is benchmarked and is edited through
MCP. Outcomes good, bad, to clean and unknown; failed inspections separate;
several components through reusable functions and collection iteration.
Outputs come from implemented algorithms, never from ground truth.

## 11. Testing and platforms

Tests with numerical assertions (never compile-only) for: OpenCV
integration (discovery, optional behaviour, modules, versions, generated
consistency, unsupported diagnostics); interoperability (formats, order,
stride, sharing, immutability, ownership, masks, spatial metadata);
algorithms (references, borders, empty inputs, invalid parameters,
degenerate cases, determinism, comparison with direct OpenCV); industrial
tools (preparation, localisation, rotation, scale, multiple, missing and
ambiguous patterns, polarity, subpixel, pairs, fitting, outliers,
insufficient support); spatial correctness (crops, resizes, fixture ROIs,
transformed outputs, recovery of original coordinates, overlay alignment,
invalid frames); frontend (dynamic registration, advanced parameters,
enums, authoring, calipers, diagnostic images, overlays, datasets, desktop
interaction); MCP (discovery, metadata, generation, pattern resources,
execution, images, geometry, overlays, batches, benchmarks); regression of
everything earlier. Windows, Linux and macOS CI kept; OpenCV-enabled jobs
added; core-only jobs prove independence; library discovery and packaging
verified; missing contrib modules recorded exactly; representative OpenCV
workflows verified headless, CLI, MCP, desktop builds and Windows desktop
e2e; Linux/macOS graphical tests where practical; no graphical claim from
compilation; licences reviewed.

## 12. Increments and scope

Lettered increments, each leaving the repository coherent and tested:
**M6-A** baseline and native integration (M5 verified, main synchronised,
OpenCV strategy, optional capabilities, cross-platform builds, baselines);
**M6-B** types and interoperability; **M6-C** generation and API coverage;
**M6-D** core image processing; **M6-E** segmentation and geometry;
**M6-F** features and localisation; **M6-G** industrial edge and
measurement tools; **M6-H** professional engineering integration;
**M6-I** hardening and acceptance.

Deferred to later milestones, with M6 representations reusable by them:
ONNX inference, deep-learning training, anomaly-model training, model
registry, AI labelling, advanced camera calibration, lens distortion,
uncertainty propagation, hand-eye calibration, scientific dataset
validation, dynamic native plugin loading, a full GPU backend, camera
drivers, PLC and robot integration, production HMI, embedded LLM agents,
full 3D, the standalone runtime compiler. Common types and contracts are
prepared for detections, segmentation masks, label maps, scalar fields,
anomaly maps, keypoints, descriptors, poses and measurement results.

Documentation to create or update: opencv-integration, opencv-coverage,
opencv-node-generation, image-formats, image-interoperability,
classical-vision, segmentation, blob-analysis, contours, feature-matching,
image-registration, pattern-matching, pattern-models, calipers,
subpixel-localization, geometric-fitting, industrial-inspection-tools,
standard-library, extension-sdk, mcp, benchmark-results, platforms,
roadmap, handoff; ADRs for significant decisions; a machine-readable
coverage manifest; durable invariants in CLAUDE.md.

## 13. Acceptance criteria

M6 is complete when the following are demonstrably working:

1. Previous workflows remain compatible.
2. The core engine builds without OpenCV.
3. OpenCV can be enabled through an optional capability.
4. Backend availability is discoverable.
5. Missing capabilities produce structured diagnostics.
6. Native dependency configuration is reproducible.
7. Relevant OpenCV versions are recorded.
8. A machine-readable API coverage inventory exists.
9. Supported, partial and excluded operations are distinguished.
10. Node generation infrastructure exists.
11. Generated code is deterministic.
12. Generated nodes use public extension contracts.
13. Manual adapter overrides are supported.
14. Images interoperate correctly with OpenCV matrices.
15. Input image immutability is preserved.
16. Image conversions have explicit semantics.
17. Relevant image formats are supported.
18. Masks and scalar fields retain their meaning.
19. Spatial metadata propagates correctly.
20. Core arithmetic and statistics operations are available.
21. Color-processing operations are available.
22. Filtering operations are available.
23. Thresholding operations are available.
24. Morphology operations are available.
25. Gradient and edge operations are available.
26. Image transformation operations are available.
27. Classical segmentation operations are available.
28. Connected component analysis works.
29. Typed blob results are available.
30. Contour processing works.
31. Feature detection works.
32. Feature matching works.
33. Image registration works.
34. Reusable pattern model resources exist.
35. Pattern preparation is separated from runtime matching.
36. Intensity-based pattern matching works.
37. Rotation-aware matching works within documented limits.
38. Initial geometric matching is evaluated and implemented where justified.
39. Multiple pattern matches can be represented.
40. Pattern results can create dynamic fixtures.
41. Professional calipers work.
42. Edge polarity and selection policies work.
43. Actual intensity and gradient profiles are inspectable.
44. Subpixel localization is verified against known ground truth.
45. Edge-pair measurement works.
46. Robust geometry fitting works.
47. Fit residuals and outliers are inspectable.
48. Find Line works.
49. Find Circle works.
50. Insufficient geometric support produces explicit failures.
51. Representative additional industrial inspection tools work.
52. Vision diagnostics integrate with vector overlays.
53. Vision diagnostics integrate with raster overlays.
54. Important advanced parameters are accessible.
55. Pattern authoring is available in the desktop application.
56. Specialized editors use extension contribution contracts.
57. Diagnostic collection policies are explicit.
58. Non-binary inspection outcomes remain supported.
59. Multiple component results remain supported.
60. An independent extension demonstrates interoperability.
61. OpenCV nodes are discoverable through MCP.
62. Agents can construct and execute vision workflows programmatically.
63. A representative industrial inspection dataset exists.
64. The industrial-inspection demonstration executes correctly.
65. Good, bad, to-clean and unknown outcomes are verified.
66. Invalid execution cases remain distinct.
67. Numerical accuracy tests exist.
68. Native resource ownership is verified.
69. Performance and conversion overhead are measured.
70. Direct OpenCV comparison benchmarks exist.
71. Memory usage and retention are measured where required.
72. Core-only CI remains passing.
73. OpenCV-enabled CI is established.
74. Actual desktop integration is verified.
75. CLI, desktop and MCP produce equivalent semantic results.
76. Documentation reflects actual behavior.
77. Remaining OpenCV coverage is explicitly tracked.
78. All relevant regression tests pass.
79. Dependency licenses are reviewed.
80. Verified work is committed and pushed.

These are refined into measurable requirements in the first architecture
increment; difficult criteria are never silently removed, complete
coverage is never claimed from a small implementation, and every deferral
names its justification, target milestone and limitation.
