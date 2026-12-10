# ADR 0039: Compact geometry storage is deferred to Milestone 9

Status: accepted (M6, compact-geometry investigation)

## Context

Polygons, contours and blob outlines are standard structures: a
`std.polygon` holds `vertices: List<std.point2d>`, and each point is a
structure value with `x`, `y` and `frame`. That keeps one representation
for every producer (Rust nodes, OpenCV adapters, future models) and lets
every node, expression, overlay and summary treat geometry like any other
value. It also costs one allocated structure per vertex. M6-E produces
long contours (the outline of a part in a 4K image) and many short ones (a
mask with thousands of components), and the M6 specification asks for
efficient large contours, with compact storage "only with measured
justification".

`crates/ov-cli/examples/geometry_bench.rs` measures today's values against
a packed baseline: one `Arc<[f64]>` of interleaved coordinates and one frame
name. It does not implement a compact value. Results are in
[benchmark-results.md](../benchmark-results.md#compact-geometry-investigation-m6)
(Windows, release, 2026-12-10). In short:

- Memory: about 285 bytes per vertex for values (estimated from type sizes
  and allocations) against 16 bytes packed.
- Building, transforming (`std.transform.apply_polygon`) and drawing
  (`overlays_of`) cost about 0.3–0.5 µs per vertex: 3–5 ms for 10 000
  vertices and 36–56 ms for 100 000. That is 100–300 times the packed
  baseline. Reading every coordinate costs 0.8 µs per 100 vertices, about 9
  times packed.
- 10 000 outlines of 32 vertices take 141 ms to build against 1.2 ms packed.
  Their overlays take 14 ms.
- JSON summaries do not grow with size (about 23 µs): lists are cut to
  `SUMMARY_LIST_LIMIT` items, so serialization is not a cost driver.
- Sharing one frame name across vertices instead of allocating one per
  vertex saves only 7–18 %, because the per-vertex structure dominates.

## Alternatives

1. **Packed storage inside `ListValue`**: a list of points stored as
   coordinates plus one frame, materialised as values on access. This needs
   `ListValue::items() -> &[Value]` to change, either to an iterator or a
   `Cow`, or to materialise lazily into a cache. That method is public SDK
   API, read at 43 places in the workspace and by every extension.
   Equality, the summary, expressions (`len`, indexing, `map`) and the
   implicit conversions contour → polygon would all need a second path.
2. **A new opaque geometry type** (`std.point_set`, a `Value::Custom`):
   compact, but it is a second representation of the same thing. Every
   polygon node would need overloads or a conversion, and expressions
   cannot see inside custom values. This is the split ADR 0038 avoids for
   rasters.
3. **Keep structured values and contain the cost**: approximation
   (`approximate_polygon`, `simple` contour chains), the `external` mode,
   area filters before outlines are made, and bounded summaries already
   keep typical inspections small. Document the cost and the trigger for
   revisiting.

## Decision

Option 3 for Milestone 6. No compact representation is added now. Compact
geometry storage (option 1, the only one that keeps a single
representation) is a Milestone 9 target, to be designed together with the
other representation work there, under these conditions:

- `ListValue` keeps a slice-like read API for non-geometry lists.
- Extensions keep depending on `ov-core` only. No OpenCV type enters the
  SDK.
- The change is measured with `geometry_bench` against the numbers in
  benchmark-results.md.

It is revisited earlier if a supported workflow spends more than about a
tenth of its run time building or transforming geometry values. The trace's
exclusive node times show this.

## Consequences

- A 10 000-point contour costs a few milliseconds to build, transform or
  draw. That is acceptable next to the image operations that produce it on
  4K images (see docs/segmentation.md#performance). A mask with 10 000
  components costs about 0.15 s in outlines alone. Blob Analysis already
  builds typed values (outlines included) only for the blobs it keeps, and
  for rejected ones only on request. docs/segmentation.md recommends
  filtering early and approximating long contours.
- Adapters keep building points with their frame, as today. Sharing a
  frame name is a free micro-improvement, not a fix.
- The benchmark stays in the repository so that Milestone 9 starts from
  measured numbers.

## Open questions

- Whether a packed list should also cover `List<Float>` (profiles, signals)
  and keypoint lists (M6-F), which have the same per-element cost.
- Whether lazily materialised values should be cached per list or
  recreated on every access.
