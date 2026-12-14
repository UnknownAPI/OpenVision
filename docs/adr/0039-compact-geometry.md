# ADR 0039: Compact geometry storage is deferred to Milestone 9

Status: accepted (M6, compact-geometry investigation); **amended by the
M6-G gate below: packed storage inside `ListValue` (option 1) is
implemented now.**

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

## Amendment: the M6-G gate (2026-12-10)

The trigger above — geometry construction above about a tenth of a
supported workflow's run time — was measured on real workflows with
`crates/ov-cli/examples/geometry_gate.rs`. It runs the example workflows
that produce the most geometry and splits each run into computation,
structured-value construction (estimated by rebuilding every top-level
output with the public constructors, shared parts once), reading,
transforms, overlays, serialization and retained memory.

With every vertex a structure value, construction was 10–27 % of the run
in the examples (multi-component 11 %, fixtured inspection 21 %, precision
measurement 21–27 %) and 20 % of a 4096 × 3000 multi-component run with
1000 parts (66 ms of 332 ms, 52 MiB in 752 000 values, nearly all blob
outlines). The trigger was met, so option 1 was implemented now, within
the conditions set above:

- `ListValue` may hold `PackedStructs`: items of one structure type as
  rows of numbers plus constant fields (a point's frame), in the
  structure's field order. `Value::packed_list` builds one. It is the same
  value: `items()` keeps its slice API and builds the items once on the
  first call (`OnceLock`); `len()`, `head(n)` (summaries, display) and the
  new `packed()` accessor never build them. Equality, types, summaries
  and every existing reader are unchanged.
- The standard library builds polygons and point lists packed
  (`geometry::xy_list`, `packed_xy`: polygons, blob outlines, contours of
  regions, edge points, inliers and outliers), and its hot readers use the
  numbers directly (`list_xy`: transforms, overlays, fits, the frame
  check).
- `ov-core` only; no OpenCV type in the SDK. The example extension builds
  its annulus polygons packed.

After the change (Windows, release, 2026-12-10):

| Workload | Run | Nodes | Construction | Reading | Transforms | Overlays | Serialization | Retained |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| precision measurement (calipers, 64 profiles, fits) | 1.24 ms | 1.13 ms | 370 µs (29.8 %) | 29 µs (2.3 %) | 0 µs (0.0 %) | 101 µs (8.1 %) | 1.26 ms (101.5 %) | 503.6 KiB, 13778 values |
| edge localization (pattern model, fixture transforms) | 22.62 ms | 22.57 ms | 26 µs (0.1 %) | 1 µs (0.0 %) | 0 µs (0.0 %) | 12 µs (0.1 %) | 37 µs (0.2 %) | 33.1 KiB, 482 values |
| pattern training (model) | 75 µs | 73 µs | 1 µs (1.6 %) | 0 µs (0.1 %) | 0 µs (0.0 %) | 0 µs (0.4 %) | 2 µs (3.2 %) | 1.5 KiB, 21 values |
| fixtured inspection (repeated transforms) | 418 µs | 368 µs | 4 µs (1.1 %) | 1 µs (0.2 %) | 0 µs (0.0 %) | 9 µs (2.1 %) | 52 µs (12.5 %) | 11.1 KiB, 32 values |
| multi-component (contours, blobs) | 1.25 ms | 1.06 ms | 14 µs (1.1 %) | 2 µs (0.2 %) | 0 µs (0.0 %) | 70 µs (5.6 %) | 262 µs (20.9 %) | 28.6 KiB, 205 values |
| multi-component, 4096 × 3000, 1000 parts | 291.54 ms | 233.63 ms | 4.31 ms (1.5 %) | 782 µs (0.3 %) | 0 µs (0.0 %) | 26.27 ms (9.0 %) | 4.57 ms (1.6 %) | 7200.6 KiB, 48013 values |

Construction is now 1–2 % of the run where geometry dominated (4K
multi-component: 4.3 ms, 7 MiB). Precision measurement remains at about
30 %: that is its per-caliper diagnostic profiles (lists of floats and
candidate structures), not geometry; they are governed by the diagnostic
level (M6-H item 14). Overlays (9 % at 4K) build shapes for every blob;
they are drawn only when a frontend asks.

Still open for Milestone 9: packed `List<Float>` (profiles, signals) and
keypoint lists; OpenCV adapters producing packed contours directly; and
whether lazily built items should be dropped again under memory
pressure.

## Amendment: Milestone 9 (2026-12-13)

What was left open is decided:

- **Lists of numbers** (profiles, residuals, matrices as lists) are stored as
  their numbers: `Value::floats` makes one, `ListValue::floats` reads any list
  of `core.float`. As for structures, the items exist once somebody asks.
- **Rows of more than plain numbers**: `PackedField` also has whole numbers,
  flags, quantities and structures within structures, so a keypoint is seven
  numbers. Fields inside a structure are named `position.x`. The enumeration
  is open (`non_exhaustive`).
- **OpenCV** contours, centroids and keypoints are packed where they are made.
- **A large list is checked once.** The values a node returns are checked
  against their type and its invariants. Every step did so again for every
  point of every outline: 90 ms of a 4096 × 3000 run with 1000 parts. A packed
  list now remembers whose rules it was found to follow.
- **Items that were built are not dropped again.** The readers that needed
  them by the thousand now read the numbers, so few lists have both; dropping
  would mean building them again at the next look.

`geometry_gate` on the same computer before and after (release, 2026-12-13):
the precision measurement with its 64 profiles holds 2 896 values in 344 KiB
instead of 13 780 in 510 KiB, and building them takes 0.30 instead of 0.45 ms.
