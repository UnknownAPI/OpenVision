# Milestone 4 — spatial vision foundations: specification

Status and evidence live in the [roadmap](../roadmap.md#milestone-4--spatial-vision-foundations);
this document says what each increment must deliver and how. Where an
increment is implemented, its ADR is authoritative and this document links
it. A design choice made here that turns out wrong is changed here and in an
ADR, not silently in code.

## Goal

Make geometry, physical quantities, coordinate frames, fixtures, regions of
interest and overlays platform concepts, so that an inspection can locate a
part, place its regions relative to the part, measure in physical units and
show what it did — headless first, in the desktop second, through
extensions throughout.

## Constraints carried over

- Everything spatial is registered through `Registrar` by `ov-std` or
  another extension. The engine and the session know no spatial type; the
  core knows only what an image must carry (its frame metadata) and the
  generic mechanisms extensions use (quantities, invariants, overlays).
- Spatial values are ordinary values: constants, variables, lists,
  optionals, subgraphs, expressions, patches, the compact projection and
  the machine interface handle them without special cases.
- A failed localization or an invalid spatial relationship makes the
  inspection **invalid** (a node error); it never produces a rejected part.
- Every new failure has a stable code (diagnostic `code`, or `NodeError.code`
  for run-time failures).
- The desktop draws and edits spatial values from backend data alone; it has
  no code per spatial type.

## Increments

### M4.0 — M3 closure and baseline (done)

Rows 1–3. See the roadmap.

### M4.1 — quantities and geometry (done; ADR 0021)

Rows 4–10. Quantity types (dimension, units, base unit), literals with
explicit units, conversion, `dimension-mismatch`, type invariants, planar
geometry types (`std.point2d` … `std.polygon`) and operations.

### M4.2 — coordinate frames and transformations (ADR 0022)

Rows 11–17.

- **Frame identity.** Every point and vector carries a `frame` field: the
  name of the coordinate system its numbers are in (a non-empty identifier;
  default `image`, the pixel frame of the inspected image). Composite
  geometry is in the frame of its points; its invariant requires all of
  them to agree. Operations on two geometries require one frame and fail
  with `frame-mismatch` otherwise. Numbers stay plain floats in the units of
  the frame.
- **Transforms.** `std.transform2d { from, to, x, y, angle, scale }` is the
  similarity transform that maps coordinates expressed in `from` to
  coordinates expressed in `to`: `p_to = scale · R(angle) · p_from + (x, y)`.
  Equivalently, it is the pose of frame `from` in frame `to`. The direction
  is part of the type's documentation, the field names and every node
  description. Invariants: finite numbers, positive scale, and a transform
  from a frame to itself is the identity.
- **Operations.** compose (`A→B` then `B→C` gives `A→C`; requires the inner
  frames to agree), invert (`A→B` gives `B→A`), identity, from-points
  (pose from an origin and an x-axis point), and apply to point, vector,
  segment, line, circle, rotated rectangle and polygon. Applying requires
  the geometry to be in `from`; an axis-aligned rectangle converts
  implicitly to a rotated rectangle.
- **Frame trees.** `std.frame_tree { transforms }` lists child→parent
  transforms. Its invariant validates the relationships: every frame has at
  most one parent, no cycles. `std.frames.resolve(tree, from, to)` finds the
  transform between any two frames of one tree through their common
  ancestor (nested frames), and fails with `frame-unknown` or
  `frame-unreachable`.
- **Structured errors.** `NodeError` gains an optional stable `code`
  (`frame-mismatch`, `frame-unknown`, `frame-unreachable`, …) next to its
  kind, serialized and documented in `docs/execution-model.md`.

### M4.3 — fixtures and image spatial metadata (ADR 0023)

Rows 18–22.

- **Image metadata (core).** An `Image` carries `ImageSpatial`: the frame
  its pixel coordinates are in (default `image`), the position of pixel
  (0, 0) in that frame (non-zero for crops) and a **source** identity (a
  53-bit hash of the pixels of the acquisition, computed once, inherited by
  derived images). Changing metadata never copies pixels. Supported
  operations propagate it: grayscale and threshold keep it, crop offsets it,
  load sets the frame. An operation that does not propagate it produces an
  image with a new source: a fixture then refuses it (safe default).
- **Fixtures.** `std.fixture { pose, source }`: the pose of the fixture
  frame (`pose.from`) in the image frame (`pose.to`), and the source of the
  image it was found in (`none` for a static fixture, valid for any image
  of that frame).
  - *Static*: a constant fixture.
  - *Dynamic*: `std.fixture.locate` finds the pose of the largest
    foreground region of a binary image (centroid and principal axis from
    image moments, direction disambiguated by the third moment), and fails
    with `localization-failed` when there is none. There is no fallback to
    an earlier pose: nothing in a run survives into the next unless it is a
    state variable, and a fixture records its source.
  - *Nested*: `std.fixture.nest(parent, pose)` places a child frame relative
    to the parent's frame; the result keeps the parent's source.
  - `std.fixture.pose_for(fixture, image)` is the only way from a fixture to
    a transform usable on an image: it checks the image's frame (`frame-mismatch`)
    and source (`stale-fixture`).

### M4.4 — regions of interest (ADR 0024)

Rows 23–28.

- `std.region { frame, contours }`: a list of closed polygons filled by the
  even-odd rule (so an annulus is two contours). Every std shape that bounds
  an area (rectangle, rotated rectangle, circle, polygon) converts to it
  implicitly; an extension adds a shape by registering its type and an
  implicit conversion to `std.region`.
- ROI shapes are ordinary types: constants, variables (the ROI of a
  product variant), upstream values (a region computed from a found
  feature), lists of ROIs.
- `std.roi.mask(image, roi, fixture?, clipping)` rasterizes a region into a
  `gray8` mask of the image (a pixel is inside when its centre is),
  placing the region through the fixture first if one is given. Clipping
  is explicit: `clip` keeps the visible part and reports the visible
  fraction; `require_inside` fails with `roi-outside-image` when any part
  is outside. A region entirely outside is reported, never silently empty.
- `std.roi.measure` reports area and bounds; `std.image.crop` cuts the
  bounding box of a region with spatial metadata kept.

### M4.V — overlays and the spatial desktop (ADR 0025)

Rows 29–36.

- **Overlays (core mechanism).** `Registrar::register_overlay(type, …)`
  attaches to a type a function from a value to drawing primitives (point,
  polyline, circle, label) in the value's frame, and optionally edit
  handles with a function that moves one. `ov-std` registers them for its
  geometry, regions, transforms and fixtures; extensions for their types.
  Overlays are separate data, never burnt into pixels.
- **Session.** For a run's values the session derives overlays; for an
  editable constant it answers "move handle h of this value to (x, y)" and
  returns the new literal. Edits go through `EditCommand`s, so undo and
  redo work unchanged.
- **Desktop.** The image viewer draws overlays of the values chosen in the
  inspector in the image's frame (using the image's pixel origin); a
  value in another frame is not drawn and the viewer says why. Rectangles,
  rotated rectangles and circles that are constants or variable values are
  edited by dragging their handles. Frames, transforms and fixtures are
  inspected like other structures and drawn as axes. Values of nested runs
  (subgraph calls, loop iterations) show their images and overlays.

### M4.6 — measurements and the extension proof

Rows 37–40.

- Measurement nodes (`std.measure.*`) output quantities:
  pixel measurements as `std.pixel_length` / `std.pixel_area`;
  physical ones need a `std.calibration { frame, pixel_size }` for the
  frame of the geometry and fail with `calibration-mismatch` otherwise.
  There is no implicit conversion from pixels to lengths.
- `std.measure.within_tolerance` compares a quantity with a nominal value
  and limits: out of tolerance is `false` (rejected), a failed measurement
  is invalid.
- The example extension, depending on `ov-core` only, adds an annulus ROI
  (type, conversion to `std.region`, overlay and handles) and a spatial
  node, and is used by the demonstration.

### M4.7 — the fixtured-inspection demonstration

Rows 41–48. `examples/fixtured-inspection`: a part is located in an image,
regions placed relative to it are inspected and measured in millimetres.
Its test suite covers nominal, translated and rotated parts, a missing
part (invalid, `localization-failed`) and an ROI outside the image. The
spatial values pass through a subgraph and lists, are changed by a patch,
appear in the compact projection and `inspect`, and the session (desktop
backend) and CLI produce the same results.

### M4.8 — hardening and acceptance

Rows 49–54: image ownership tests for the new operations, benchmark
figures for rasterization, localization and transforms, all suites, and the
documentation pass.

## Out of scope for M4

Lens distortion and camera calibration (Milestone 7), 3D, contours and
edge-based localization, pattern matching, uncertainty propagation,
non-uniform pixel scale, affine units.
