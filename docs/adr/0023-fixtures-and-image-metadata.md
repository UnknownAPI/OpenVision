# ADR 0023 — Fixtures and spatial metadata of images

Status: accepted (milestone 4, increment M4.3).

## Context

A fixture is the pose of a part in an image: inspections define their
regions and measurements relative to the part, and the fixture places them
wherever the part lies. Criteria (roadmap M4 rows 18–22): static, dynamic
and nested fixtures; an invalid fixture must not silently reuse a stale
pose; spatial metadata propagates through supported image operations.

Two facts drive the design. A pose is only meaningful for the image it was
found in. And positions found in a derived image (a crop) must be in the
coordinates of the original, or every crop silently shifts results.

## Alternatives

**Where image metadata lives**

1. *In `ov-core`'s `Image`* (chosen): frame, pixel origin and source travel
   with every image whoever produced it; an extension's operation that
   ignores them produces an image that is its own source, which fixtures
   then refuse — the safe direction.
2. *A separate `std.spatial_image` structure:* every image operation would
   need a second variant, and extensions would not know it.
3. *A generic key–value map on images:* flexible, but nothing would give
   "frame" a meaning the platform can check.

**Telling acquisitions apart**

1. *A content hash of the pixels* (chosen): deterministic (reports and
   tests are reproducible), needs no global state, computed once per buffer
   on first use, inherited by derived images. Two identical captures share
   a source, and a pose found in one is correct for the other.
2. *A process-wide counter:* differs between runs and processes and with
   parallel execution order, so reports would not be deterministic.
3. *Pointer identity:* not serializable, so a fixture could not record it.

**Stale poses.** Nothing in a run survives into the next run except state
variables, so a stale pose can only enter through a state variable, a
constant or a fixture applied to the wrong image. Recording the source in
the fixture and checking it in the one node that turns a fixture into a
transform for an image (`std.fixture.pose_for`) catches all three.
Localization that finds nothing fails (`localization-failed`) instead of
returning a default.

## Decision

- `ov-core`: `Image` carries `ImageSpatial { frame, origin_x, origin_y }`
  (default frame `image`, origin 0) and a source: a 53-bit hash of the
  acquisition's pixels (`Image::source`), safe as a JSON number.
  `with_spatial`/`with_frame` share pixels; `derived_from(parent)` takes the
  parent's metadata and source. Summaries (`ValueSummary::Image`,
  `ImageInfo`) carry frame and origin.
- `ov-std` image nodes: `load` takes a `frame` (default `image`);
  `to_grayscale` and `threshold` keep metadata; `crop` (axis-aligned
  rectangle in the image's frame) keeps frame and source and moves the
  origin; `set_frame` renames; `placement` reports frame, origin and source.
- `std.fixture { pose: std.transform2d, source: optional<int> }`, the pose
  from the fixture frame into the image frame. Invariant: the two frames
  differ. Static fixtures are constants (`source` none). Dynamic:
  `std.fixture.locate` (centroid and principal axis of a mask's foreground,
  direction from the third moment; `localization-failed`,
  `localization-ambiguous`), `std.fixture.found_in(pose, image)`. Nested:
  `std.fixture.nest(parent, pose)` keeps the parent's source.
  `std.fixture.pose_for(fixture, image)` checks frame (`frame-mismatch`)
  and source (`stale-fixture`) and gives the transform.

## Consequences

- Positions found in a crop are in the full image's frame; a fixture found
  in a crop fits the full image.
- Hashing costs one pass over the pixels the first time an acquisition's
  source is needed (when a derived image is made or a fixture checked).
- An extension's image operation that does not call `derived_from` breaks
  the chain: its output is a new source. That is safe but may surprise; the
  SDK documentation says so.
- Localization by moments suits one dominant part per mask. Symmetric parts
  have no orientation (`localization-ambiguous`) unless orientation is
  turned off.

## Open questions

- Resampling operations (resize, rotate) need a scale or full transform in
  `ImageSpatial`, not just an origin.
- Should the session expose a fixture's validity for the displayed image in
  the desktop (a "stale" badge)?
- Feature-based localization (edges, patterns) will produce poses through
  `std.fixture.found_in`; no new mechanism is planned for it.
