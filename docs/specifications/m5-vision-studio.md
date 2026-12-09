# Milestone 5 — Professional Vision Studio: specification

Recorded from the project owner's brief of 2026-12-09 so that it survives
session interruptions. The wording is condensed; no requirement is
dropped. The [roadmap](../roadmap.md#milestone-5--professional-vision-studio)
holds the acceptance criteria with status and evidence; ADRs record the
decisions taken while implementing.

## Objective

Turn the desktop application into a professional machine vision
engineering environment: engineering productivity, spatial accuracy,
responsiveness, extensibility and reliable interaction. It should feel like
an engineering IDE, not a dashboard or a simple node editor.

## 1. Merge and synchronise

PR #3 (M4 closure and M4.5) may be merged once CI is green on its actual
head, no blocking review comment is open, the branch state is understood
and the PR holds only the intended changes; history is preserved. Then
synchronise with `main` and create the M5 feature branch. The
authorisation covers PR #3 only. Git policy as in CLAUDE.md: coherent
commits, regular pushes, never push to `main`, never force-push, no remote
branch deletion without authorisation, maintain a PR, do not merge the M5
PR without authorisation.

## 2. Review and verify

Read CLAUDE.md, README and the relevant docs (product vision, architecture,
roadmap, handoff, testing, desktop, editing session, execution model,
tracing, spatial architecture, coordinate frames, fixtures, ROI, overlays,
image spatial metadata, machine interface, AI-native architecture, MCP,
agent tools and permissions, ADRs, specifications). Verify the reported
state against the repository (M4 and M4.5 implemented; five CI jobs; nine
Windows e2e scenarios; 185 frontend tests; MCP tests; partial criteria for
graphical handle manipulation; unreviewed overlay screenshots; no macOS).
Do not restart completed work. Establish a verified baseline first.

## 3. Close the remaining M4 interaction criteria

Close M4 rows 29–32 and 55 with meaningful verification. Provide a
**read-only, controlled test interface** of the viewer exposing: viewport,
image-to-screen transformation, selected overlay or ROI identity, handle
identities and screen coordinates, active interaction mode, rendering
readiness. It must not let tests bypass normal editing. End-to-end tests use
**real pointer interactions in the built desktop application** to verify:
rectangle translation and resizing, rotated rectangle rotation, circle
translation and resizing, fixture-relative ROI editing, variable-bound ROI
editing, frame preservation, undo and redo, backend geometry after the
interaction, rendering after it, and editing under zoom and pan. A test
passing because a command changed the ROI directly is not evidence.
Review screenshots where possible; if artifacts cannot be downloaded,
preserve them and document how a person reviews them. Never claim a visual
review that did not happen.

## 4. Architectural principles

The Rust backend stays authoritative for workflow semantics, execution,
runtime values, spatial transformations, geometry validity, resource
ownership, editing transactions and diagnostics. The frontend presents and
interacts; no second semantic engine in JavaScript. Engineering operations
stay reachable through shared services and, where appropriate, the CLI and
MCP. The viewer serves built-ins and extensions through public contracts;
no single enormous component. The production engine stays independent of
viewer and debugger; ordinary execution needs no AI model, GUI or network.

## 5. Viewer architecture

Separate: image resources and handles; decoding and transport; viewport
state; image-to-screen transforms; raster rendering; vector overlay
rendering; interactive tools; hit testing; layers; selection; measurement
tools; viewer contributions from extensions. Choose rendering technologies
(Canvas 2D, WebGL, WebGPU, SVG) by measured performance, compatibility,
precision and maintainability; not WebGPU for its own sake; leave room for
accelerated rendering later. ADR for the rendering decisions.

## 6. Core viewer capabilities

Fit; 100 % (actual pixels); configurable zoom levels; smooth zoom centred
on the pointer; pan by mouse and keyboard; reset; fullscreen or maximised
viewer; navigator or minimap; pixel coordinates, intensity, channel values;
dimensions, format, metadata; coordinate-frame selection; calibrated and
fixture-relative coordinate display. Precise interaction at very high zoom.
Spatially consistent under high DPI, device-pixel ratios, panel and window
resizing, zoom, pan, cropped, resized and rotated images and fixture
transformations. Define and test the screen ↔ image ↔ frame mapping;
keep M4's pixel-centre conventions.

## 7. Large images

Usable with 1920×1200, 4096×3000, 6000×4000 and larger where memory allows.
Where measurements justify: bounded caches, thumbnails, viewport-specific
rendering, progressive previews, pyramids, tiles, region retrieval,
reduced-resolution previews, GPU texture reuse, efficient decoding. Never
re-transfer full-resolution buffers during ordinary zoom or pan; avoid
copies; keep the UI responsive; measure latency and memory; document
limits. Binary image transport; no Base64 through ordinary JSON APIs
(protocol-mandated encodings such as MCP image content are acceptable).

## 8. Multiple images and comparison

Modes: single, side by side, horizontal and vertical split, synchronised
zoom and pan, before/after, blending, difference, flicker, swipe. Sources:
acquisition, intermediate, threshold, mask, reference, current and previous
inspection, another sample. Prioritise single and side-by-side with
synchronised navigation; add the others once alignment and frame semantics
are correct. Never compare spatially incompatible images as if aligned.
An intermediate image can be pinned while inspecting another node; pinned
images follow defined lifetime and memory-budget policies.

## 9. Overlay system

Primitives: points, point collections, crosshairs, lines, segments,
polylines, arrows, circles, ellipses, rectangles, rotated rectangles,
polygons, contours, axes, text, labels, linear/diameter/radius/angular
dimensions, raster masks, heatmaps, extension-defined primitives. Reuse the
existing geometry and spatial types. Metadata per overlay: stable identity,
frame, source node, execution identity, layer, visibility, stroke colour and
width, fill, opacity, line style, label, priority, semantic purpose,
optional selection information. Define image-space versus screen-space
properties (e.g. a rectangle scales with zoom, its handles do not).
Overlays are non-destructive; only an explicit render or export changes
pixels.

## 10. Layers and scene management

A layer manager: named layers, visibility, ordering, grouping, per-layer and
global opacity, locking, filters by source node, overlay type and execution
context, selection and highlighting, hide all, display presets. Purposes:
debug, diagnostic, inspection, operator, interactive, ground truth,
comparison, AI-generated proposal. Separate persisted semantic overlay data
from transient presentation settings: hiding diagnostics never changes the
workflow. Prepare for production export omitting debug overlays later
without implementing production compilation now.

## 11. Programmable overlay nodes

A coherent initial subset of: draw point, line, geometry, circle,
rectangle, polygon, text, dimension, axes, mask, heatmap; create/set style,
colour, label, visibility; transform, merge, filter overlays; render
overlays into an image. Generic contracts, not one implementation per
geometry type. Conditional styling through the existing language, e.g.
`measured_circle → Draw Geometry → Set Color(if passed then green else red)
→ Merge with text → publish`. Overlays can be collected, combined, returned
from functions and published as outputs; no custom frontend code needed.

## 12. Interactive tools

Extensible tool architecture. Initial tools: select, pan, zoom, create
rectangle, rotated rectangle, circle, polygon, line, point; translate,
resize, rotate; vertex editing. Hover feedback, hit testing, multiple
selectable objects with priority, fixed-size handles, modifiers,
constrained movement, aspect ratio, Escape to cancel, undo/redo, numeric
editing. Lifecycle: start, temporary preview, update, commit, cancel. One
drag is one semantic transaction. Previews never bypass backend validation.
Tools are reusable later for annotation, calibration and metrology.

## 13. Fixture-aware ROI authoring

Select a source image and a runtime fixture, create a region relative to
it, inspect its numbers, move and resize it over the image keeping its
fixture-relative geometry, switch to another sample and see it follow the
new pose. No manual coordinate conversion; explicit frame choice when
creating; missing or invalid fixtures shown; no stale transforms; no
editing through non-invertible or class-changing transformations.
Automated verification over several translated and rotated images.

## 14. Engineering inspection tools

Pixel inspection (coordinates, grey or channel values, metadata, calibrated
or fixture-relative coordinates where valid). Histograms per channel for
the whole image or a selected ROI with min, max, mean, standard deviation
and practical percentiles, computed by reusable backend functionality.
Intensity profiles along a drawn line: distance, intensity, channels,
units, optional averaging width, hover highlights the image location.
Exploratory measurements (distance, angle, circle and rectangle dimensions,
area) using the unit and calibration system, clearly distinguished from
published workflow measurements; no claims beyond the calibration model.
Subpixel algorithms are later milestones.

## 15. Debugger

Trace inspection, node status, intermediate values and images, structured
errors, nested subgraph navigation, loop iteration selection, locals,
branch inspection, timing, spatial context. Debug execution where
appropriate: breakpoints before/after nodes, pause, resume, step into,
over, out, run to node where semantics permit, stop, inspect while paused.
Same semantics as ordinary execution; no second interpreter; no stepping by
re-running the workflow; no duplicated side effects when stepping back or
selecting an earlier trace event. Distinguish live paused state, historical
trace, retained values, not retained values, values that no longer exist.
No implied reverse execution. Cancellation and budgets keep working.

## 16. Selective execution and recomputation

Modes: whole workflow, selected output, selected node with dependencies,
subgraph alone, current sample, manual, automatic after parameter edits.
Review the planner first; implement only correct semantics; never skip
required dependencies or ordered effects. Classify operations by purity,
determinism, state, effects, resources, hardware, cacheability.
Conservative policies: pure workflows may recompute automatically;
stateful, hardware or effectful ones need an explicit safe policy; a
preview never triggers external actions. Debounce, cancel obsolete runs,
identify the latest result, mark stale results, protect against
overlapping edits and runs, explicit cache invalidation where caching
exists. No compiler-level incremental execution in M5.

## 17. Dataset foundation

Create datasets; import files and folders; stable sample ids; names;
metadata; thumbnails; tags; good/defective/unknown classification;
filtering; search; ordering; previous/next; a sample as workflow input; run
on it; view results and overlays. Datasets are independent of workflows. A
coherent project resource and manifest strategy (relative paths, linked
external resources, managed resources, missing files, checksums,
portability, stable identities, future immutable versions and annotations).
No image collections in workflow JSON; no unnecessary copies; documented
ownership and portability; compatible with future video, camera and
production sources.

## 18. Dataset playback

Thumbnail strip or grid, current sample, count, next/previous, keyboard,
filters by tag, classification and latest result, run current sample,
automatic run on change subject to the execution policy, pinned and
compared samples. Ground truth is separate from predictions; a workflow
change never overwrites an expected classification. Sample states: not
executed, accepted, rejected, invalid, cancelled, stale. No annotation
editor yet, but the sample and spatial model must admit labels, masks,
boxes and expected measurements later.

## 19. Lightweight batch execution

Run a workflow over a selection of samples on the shared runtime with
progress, cancellation, per-sample results and durations, accepted,
rejected and invalid counts, selection of a failed sample with its image
and retained results, and a machine-readable summary. A limited comparison
against expected classifications where present. Invalid is never counted as
accepted or rejected. No scientific validation framework (M8); the API must
be reusable by it.

## 20. Graph editor

Without a rewrite: multi-selection, copy/paste, duplicate, delete,
align, distribute, fit selection, graph search, node and connection
navigation, visual comments, named and coloured visual groups (collapsible
where appropriate), minimap, keyboard shortcuts. Visual groups never change
execution and live in the editor layout, not the semantic workflow.
Distinguish visual groups, executable subgraphs, reusable functions and
templates. Undo/redo for layout changes with predictable user-facing
behaviour.

## 21. Reusable functions and templates

Create functions, edit interfaces, descriptions and categories, search,
open definitions, navigate to instances, inspect dependencies, duplicate,
create a workflow from a template; a minimal import/export if justified.
Design for versioned cross-project libraries (functions, types, nodes,
resources, docs, tests, benchmarks, dependencies) without a package
manager; stable identifiers, no collisions on import.

## 22. Project workspace

The smallest coherent subset of: multiple documents, tabs, nested function
tabs, project explorer, search, dataset and image workspaces, results,
diagnostics, recent resources, unsaved changes, recoverable session state,
preferences, layout persistence. No generic IDE framework without
immediate use; resizable panels; few modal dialogs.

## 23. Extensible viewer and editor contributions

Public contracts for image viewers, raster and overlay renderers, custom
primitives, interaction tools, geometry and ROI editors, inspectors, plots,
histograms, profiles, diagnostic panels, dataset preview providers, future
annotation tools — without modifying the core viewer. Distinguish
declarative contributions, frontend components, backend computation
providers and rendering extensions; document lifecycle, identity,
capabilities and compatibility; an independently implemented example
contribution. Do not claim dynamic frontend loading if it is build-time
linked.

## 24. AI-agent accessibility

New semantic capabilities through shared services and MCP: discover and
inspect datasets, select samples, retrieve sample images and
classifications, run workflows on samples, supported batches, results,
overlays, histograms, profiles, measurements, create or modify ROIs, traces,
parameters, create functions, apply patches. Existing permissions,
transactions and limits; no unrestricted filesystem; no duplicated
behaviour in MCP handlers; paginated and bounded retrieval; structured
spatial information besides rendered previews. Document which
capabilities are presentation-only.

## 25. Annotation and edge AI readiness

Reuse M5 tools later (polygon → segmentation, box → detection, point →
keypoints, mask and heatmap overlays, samples with predictions and ground
truth, coordinate mappings for model pre- and postprocessing). Prepare for
detection boxes, masks, instance masks, anomaly scores and heatmaps,
keypoints, poses, OCR regions. ONNX is M6.5; labelling, training, active
learning are M8/M8.5.

## 26. Performance and memory

Baselines before major viewer changes. Measure image loading, binary
transfer, time to first image, responsiveness, zoom/pan, overlay rendering,
hit testing, large contours, ROI manipulation, histograms, profiles,
thumbnails, dataset navigation, memory, debug trace overhead, retained image
memory, batch overhead; 10, 100, 1 000 and 10 000 primitives where
practical; representative image sizes. Keep the region vertex baseline;
compact geometry only where profiling justifies it. Bounded caches and
explicit retention; do not keep every full-resolution sample image. Report
measurements with OS, hardware and conditions; no unmeasured frame rates.

## 27. End-to-end demonstration

A new example workspace with deterministic synthetic (or properly licensed)
images: a dataset of translated and rotated components, acceptable and
defective parts, a reusable inspection function, a fixture-relative ROI,
spatial measurements, published results, several overlay layers, dataset
playback, interactive ROI adjustment, histogram, profile, intermediate
image comparison, nested debugging, batch execution, programmatic
inspection through MCP. Invalid cases: missing part, invalid fixture,
region outside the image, missing image resource, failed measurement.
Accepted, rejected and invalid stay distinct. Actual graphical interaction
in the built desktop application; mocked frontend data is not enough.

## 28. Cross-platform verification

Keep Windows and Linux CI and the nine desktop scenarios; add M5
scenarios. Where practical, macOS CI: headless, then frontend and desktop
compilation. A build is not interaction verification; if hosted macOS e2e is
impractical, document it with a reproducible manual procedure. Review
high DPI, graphics acceleration, pointer, modifiers, paths, dialogs, image
transport, window management. Headless operation without Tauri system
dependencies stays.

## 29. Automated tests

Viewer (mapping, zoom/pan, high DPI, resizing, multiple views, resource
lifetimes, bounded caches, stale handles); overlays (transforms,
visibility, ordering, styling, selection, hit testing, fixture-relative
rendering, nested association, extension contributions); interactive
editing (creation, handles, translate, resize, rotate, vertices, cancel,
undo/redo, invalid transforms, backend equivalence); debugging
(breakpoints, pause/resume, stepping, nested, locals, cancel while paused,
side effects, cleanup); datasets (import, ids, relative and external paths,
missing resources, thumbnails, playback, switching, ground truth, batch
cancellation, classification, memory bounds); programmatic interfaces
(discovery, samples, images, overlays, histograms, profiles, batch results,
permissions, limits, CLI/MCP equivalence). Frontend fixtures generated from
backend registrations; no tests passing only on mirrored mocks; desktop e2e
for real interaction.

## 30. Sequence

- **M5.0** merge PR #3, synchronise, review, baselines, close the ROI
  interaction criteria, handle dragging in CI, visual review process.
- **M5.1** rendering architecture, viewport model, transforms, high DPI,
  large images, image resource management.
- **M5.2** overlay scene, layer manager, overlay nodes, interactive tools,
  fixture-aware editing, extension contribution proof.
- **M5.3** multiple views, comparison, histograms, profiles, exploratory
  measurements, performance.
- **M5.4** breakpoints, pause/resume, stepping, nested values, controlled
  recomputation, cancellation, resource lifetimes.
- **M5.5** manifests, resources, import, thumbnails, tags and
  classification, playback, workflow inputs, batch execution.
- **M5.6** visual groups, comments, copy/paste, navigation, function
  library, workspace.
- **M5.7** shared operations, MCP extensions, dataset and visualisation
  discovery, analysis tools, end-to-end demonstration.
- **M5.8** benchmarks, memory, regression, cross-platform CI, desktop
  scenarios, docs, acceptance review, PR.

Every increment leaves the repository coherent and tested.

## 31. Out of scope

Comprehensive OpenCV, commercial pattern matching, advanced edge and
caliper tools, full camera calibration, precision metrology optimisation,
ONNX inference, training, full annotation workspace, active learning,
advanced dataset versioning, scientific validation, dynamic native plugin
loading, embedded LLM assistant, production runtime compilation, camera
drivers, PLC, production HMI, 3D rendering. Stay compatible with them
without speculative placeholders.

## 32. Documentation

Create or update: viewer-architecture, image-viewer, overlays,
interactive-tools, debugger, datasets, dataset-playback, project-resources,
desktop, editing-session, extension-sdk, mcp, ai-native-architecture,
testing, benchmark-results, roadmap, handoff. ADRs for significant
decisions. CLAUDE.md gets durable conventions, not status. Docs state
accurately what is complete, partial, deferred and unverified.

## 33. Acceptance criteria

1. Outstanding M4 ROI interaction criteria are verified.
2. Actual desktop handle dragging is covered by end-to-end tests.
3. Fixture-relative editing preserves original frame identity.
4. Viewer coordinate mappings remain correct under zoom and pan.
5. High-DPI coordinate behaviour is tested.
6. Large images can be inspected within documented resource limits.
7. Pixel inspection works.
8. Multiple images can be inspected and compared.
9. Synchronised view navigation works where spatially compatible.
10. Intermediate images can be pinned.
11. Image retention is bounded.
12. Overlay layers can be managed.
13. Overlay visibility and ordering work.
14. Overlay styling is configurable.
15. Overlays support appropriate fixture transformations.
16. Overlay selection and hit testing work.
17. Programmable overlay construction nodes work.
18. Conditional overlay styling is possible.
19. Interactive geometry creation works.
20. Interactive geometry editing supports undo and redo.
21. Custom visualisation contributions are demonstrated.
22. Histograms use actual image data.
23. Intensity profiles use actual image data.
24. Exploratory measurements use the existing spatial and unit system.
25. Nested execution values can be inspected.
26. Local variables can be inspected where retained.
27. Breakpoints and supported stepping use the real execution engine.
28. Debugging does not duplicate side effects.
29. Cancellation works during supported debug operations.
30. Automatic recomputation follows explicit execution policies.
31. Obsolete execution results cannot silently replace current results.
32. Datasets can be created and populated.
33. Dataset samples have stable identities.
34. Dataset images can be browsed.
35. Basic sample classification and tags work.
36. Ground truth remains separate from predictions.
37. Selected samples can supply workflow inputs.
38. Dataset playback works with fixture-relative inspections.
39. Lightweight batch execution works.
40. Batch execution is cancellable.
41. Accepted, rejected and invalid batch outcomes remain distinct.
42. Visual node groups do not change execution semantics.
43. Copy and paste preserves valid graph structure.
44. Reusable functions are discoverable and navigable.
45. New semantic operations use shared application services.
46. Relevant new capabilities are accessible through MCP.
47. Resource and permission restrictions remain effective.
48. The end-to-end engineering demonstration succeeds.
49. Existing workflows remain compatible.
50. Existing regression tests pass.
51. New backend and frontend tests pass.
52. Actual desktop end-to-end scenarios pass in CI.
53. Performance and memory measurements are documented.
54. Platform-specific verification is accurately reported.
55. Documentation reflects the actual implementation.
56. Verified implementation increments are committed and pushed.

Criteria may be refined from concrete architectural findings; a difficult
requirement is never removed silently, and a deferred criterion needs a
documented justification and a roadmap entry.

## 34. Working rules

Autonomous and incremental: inspect, define, implement the smallest
coherent solution, test, format and lint, verify backend and frontend, fix
regressions, document, commit, push. No confirmation for routine
decisions; do not stop at architecture documents; no speculative
dependencies; check licences; do not terminate user-opened applications;
do not claim desktop verification from component tests; never fabricate
visual review, benchmarks or evidence; document genuine blockers and
continue with independent work; preserve progress across container
recycling.
