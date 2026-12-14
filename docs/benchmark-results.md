# Benchmark results

Recorded measurements. The method is described in
[benchmarking.md](benchmarking.md). Numbers are from one development machine
and are only comparable with each other.

Machine: Intel Core i7-12700K, 32 GB RAM, Windows 11, rustc 1.99.1, release
profile. Command, unless stated otherwise:

```sh
cargo build --release -p ov-cli
target/release/ov bench <workflow> [-i …] --iterations 5000 --warmup 500
```

Medians are reported because the distribution has a long tail on a desktop
operating system; `load` reads a file on every run.

## Milestone 1 baseline (before the type-system work)

Commit `30e8bdb` plus the preparation timing added to `ov bench`.
Workflow: `examples/foreground-ratio`, `-i image_path=sample.ppm` (4×4 image).

| Measure | min | median | mean | p95 |
| --- | ---: | ---: | ---: | ---: |
| Run, total | 22.6 µs | 31.5 µs | 49.9 µs | 124.7 µs |
| Run, engine overhead (7 nodes) | 1.3 µs | 1.9 µs | 2.7 µs | 5.1 µs |
| Scalar node (`ratio`, `compare`) | <0.1 µs | 0.1 µs | 0.2 µs | 0.3 µs |
| Parse document (one-time) | 9.0 µs | 11.1 µs | 13.8 µs | 20.8 µs |
| Validate and plan (one-time) | 5.0 µs | 6.5 µs | 8.1 µs | 12.8 µs |
| Create node objects (one-time) | 0.2 µs | 0.3 µs | 0.4 µs | 0.6 µs |

## After Milestone 2 (types, generics, variables, expressions, panic containment)

Commit following `6a78376` (the one that adds panic containment), same
machine and command. Each figure is the range of the medians of three
invocations of `ov bench` (5000 measured runs each).

### `examples/foreground-ratio` — unchanged workflow, for comparison

| Measure | Baseline median | Now, median | Change |
| --- | ---: | ---: | --- |
| Run, total | 31.5 µs | 24.4–25.1 µs | within the noise of the file read in `load` (21.9 µs of it) |
| Run, engine overhead (7 nodes) | 1.9 µs | 1.8 µs | none measurable |
| Scalar node (`ratio`, `compare`) | 0.1 µs | 0.1 µs | none |
| Parse document (one-time) | 11.1 µs | 10.4–10.5 µs | none measurable |
| Validate and plan (one-time) | 6.5 µs | 10.4–10.8 µs | about +4 µs (+60 %) |
| Create node objects (one-time) | 0.3 µs | 0.3 µs | none |

The run path did not get slower: type resolution, conversions and variable
scopes are decided when the plan is built, and `catch_unwind` around each
node costs nothing measurable when no node panics. Compilation costs more
because it now resolves structured types and type parameters for every
port; it happens once per edit or load, not per run.

### `examples/dimensional-inspection` — the Milestone-2 feature set

9 nodes, 4 variables, 5 expressions (one of them for an execution
variable), list input of 4 floats, structure and opaque values.

| Measure | min | median | p95 |
| --- | ---: | ---: | ---: |
| Run, total | 4.3 µs | 4.5–4.6 µs | 4.7–5.9 µs |
| Run, engine overhead (includes evaluating the expressions) | 3.0–3.1 µs | 3.4–3.5 µs | 3.7–4.4 µs |
| Node (`report`, builds a structure) | 0.1–0.2 µs | 0.2 µs | 0.3 µs |
| Parse document (one-time) | 22.5–23.4 µs | 24.4–25.2 µs | 30.1–53.4 µs |
| Validate and plan (one-time) | 52.7–53.3 µs | 58.8–60.5 µs | 78.6–124.5 µs |
| Create node objects (one-time) | 0.3 µs | 0.4 µs | 0.7 µs |

Expressions are evaluated while a node's inputs are gathered, so their cost
appears as engine overhead, not as node time: about 3.4 µs for this workflow
against 1.8 µs for seven nodes without expressions. Compiling is roughly six
times the foreground-ratio figure; it includes parsing and type-checking the
five expressions and inferring the type parameters of eight generic nodes.

Not measured: large graphs, long lists, large expressions, the desktop
application's edit round trip (a full recompile and document snapshot per
command), and memory use.

## After Milestone 3 (subgraphs, control flow, state, traces, patches)

Commit following `702020c` (Milestone 3.7), same machine, rustc 1.99.1,
release profile.

### Flat workflows — unchanged files, for comparison

`ov bench … --iterations 5000 --warmup 500`, range of the medians of three
invocations.

| Measure | After Milestone 2 | Now | Change |
| --- | ---: | ---: | --- |
| `foreground-ratio`: run, total | 24.4–25.1 µs | 24.0–24.7 µs | none measurable (21.9 µs of it is the file read) |
| `foreground-ratio`: engine overhead (7 nodes) | 1.8 µs | 2.0–2.1 µs | about +0.2 µs |
| `foreground-ratio`: parse | 10.4–10.5 µs | 10.9–11.1 µs | about +0.5 µs |
| `foreground-ratio`: validate and plan | 10.4–10.8 µs | 10.5–10.9 µs | none measurable |
| `dimensional-inspection`: run, total | 4.5–4.6 µs | 4.7–4.9 µs | about +0.2 µs |
| `dimensional-inspection`: engine overhead | 3.4–3.5 µs | 3.6–3.8 µs | about +0.2 µs |
| `dimensional-inspection`: parse | 24.4–25.2 µs | 26.3–26.4 µs | about +1.5 µs |
| `dimensional-inspection`: validate and plan | 58.8–60.5 µs | 57.9–58.8 µs | none measurable |

A flat workflow pays about 0.2 µs per run for what Milestone 3 added to
every run: budget accounting per node, the bookkeeping for nested runs and
`end_run` for every node that executed. The cause was not broken down
further.

### Structured execution, traces, validation, projections, patches

```sh
cargo run --release -p ov-cli --example m3_bench
```

(`crates/ov-cli/examples/m3_bench.rs`; the workflows are generated there.)
Each figure is a median — of 20 runs for the largest loop, 100 to 5000
for the others, after a tenth as many unmeasured ones. The second column
is the lowest and highest median of three invocations.

| Measure | Median: lowest – highest of three invocations | Last invocation |
| --- | ---: | --- |
| Flat workflow, 100 nodes in a chain: run | 27.5 µs – 28.1 µs | 281 ns per node |
| `for_each` over 1000 items, body of one node | 623.3 µs – 629.5 µs | 630 ns per iteration |
| The same with the node behind a `call` | 1.22 ms – 1.23 ms | 601 ns per call more than the body directly |
| The same behind an `if` (half of the items take each branch) | 1.26 ms – 1.27 ms | 632 ns per decision more than the body directly |
| `for_each` over 100 000 items, body of one node | 63.39 ms – 64.24 ms | 640 ns per iteration; the report keeps 32 iterations |
| 200 `set` nodes, each reading and writing a state variable | 61.7 µs – 61.9 µs | 310 ns per read and write |
| 200 nodes, each evaluating an expression that reads the previous one | 56.4 µs – 57.8 µs | 289 ns per node, for comparison |
| `component-inspection`: run, trace level minimal | 19.6 µs – 19.8 µs | 32 node executions in 10 subgraph runs |
| `component-inspection`: run, trace level normal | 19.8 µs – 19.9 µs | 32 node executions in 10 subgraph runs |
| `component-inspection`: run, trace level debug | 27.0 µs – 27.5 µs | 32 node executions in 10 subgraph runs |
| 1000 iterations with a call, every one recorded, level minimal | 1.18 ms – 1.19 ms | 1186 ns per iteration |
| 1000 iterations with a call, every one recorded, level normal | 1.54 ms – 1.55 ms | 1540 ns per iteration |
| 1000 iterations with a call, every one recorded, level debug | 2.16 ms – 2.20 ms | 2196 ns per iteration |
| `component-inspection`: events from a finished report | 7.9 µs – 8.0 µs | 42 events |
| `component-inspection`: parse the file | 62.7 µs – 63.1 µs | 7 nodes, 6 subgraphs |
| `component-inspection`: validate and plan | 102.0 µs – 104.9 µs |  |
| 1000 nodes in a chain: validate and plan | 3.48 ms – 3.66 ms | 3619 ns per node |
| `component-inspection`: compact projection | 41.9 µs – 42.6 µs |  |
| `component-inspection`: `inspect` (compiles, hashes, measures sizes) | 312.2 µs – 322.6 µs |  |
| 1000 nodes in a chain: compact projection | 1.61 ms – 1.63 ms |  |
| `component-inspection`: content hash | 36.1 µs – 36.8 µs |  |
| `component-inspection`: dry run of a patch of 3 operations | 287.0 µs – 288.9 µs | validation policy `executable` |
| The same applied and undone | 293.7 µs – 298.0 µs | two changes of the document |
| `component-inspection`: document snapshot for a frontend | 122.5 µs – 123.1 µs | compiles the workflow |

Reading the figures:

- **A subgraph run costs about 0.6 µs** beyond the nodes in it, whether a
  loop makes it (one iteration) or a `call` or an `if` does: inputs are
  matched to the subgraph's declarations, variables are initialised, the
  outputs are published and checked, and a report is built. Nothing is
  compiled or validated per iteration; each body has one executor that is
  built with the plan.
- **Loops are linear**: 1000 and 100 000 iterations cost the same per
  iteration.
- **A state variable** read and written by a `set` node costs about as
  much as any node that evaluates an expression.
- **Trace levels**: on the example the difference between `minimal` and
  `normal` is not measurable, because the report is small; `debug` adds
  about 40 % for formatting every value. With every one of 1000 iterations
  recorded, `normal` costs about 0.35 µs per iteration more than `minimal`
  and `debug` about 0.65 µs more than `normal`. With the default bound of
  32 recorded iterations per loop this cost does not grow with the loop.
- **Validation** of the example takes about 0.1 ms, a dry run of a patch
  about 0.3 ms (it validates the result and summarises the change), the
  compact projection 0.04 ms. All are far below anything a person or a
  program waiting for an answer would notice at this size; 1000 nodes
  validate in under 4 ms.

Not measured: memory use and allocations; images inside loops; `repeat`
and `try` on their own; deeply nested calls; workflows of more than 1000
nodes; the desktop application's round trip per edit; anything on another
machine or operating system.

## Milestone 4 (spatial operations)

**Another machine:** a Linux cloud container (Intel Xeon @ 2.30 GHz, 4
vCPUs, rustc 1.97.0, release profile), at commit `9e6063f` plus the
benchmark program. These figures are not comparable with the Windows
figures above; nothing earlier was re-measured here.

### Spatial nodes and the demonstration

```sh
cargo run --release -p ov-cli --example m4_bench
```

(`crates/ov-cli/examples/m4_bench.rs`; the images and workflows are
generated there.) Each operation runs as a workflow of one node, so every
figure includes the engine's cost of a node (first row). Each figure is a
median of 200 to 20 000 runs after a tenth as many unmeasured ones; the
second column is the lowest and highest median of three invocations, the
note is from the last one.

| Measure | Median: lowest – highest of three invocations | Note |
| --- | ---: | --- |
| One node on a 1×1 image (`count_nonzero`): engine cost per node | 474 ns – 478 ns |  |
| `count_nonzero` over 1000×1000 (reading every pixel, for comparison) | 379.77 µs – 384.25 µs | 0.38 ns per pixel |
| `std.roi.statistics`, rectangle 800×600, on 1000×1000 | 324.82 µs – 327.17 µs | 0.68 ns per pixel inside |
| `std.roi.mask`, rectangle 800×600, on 1000×1000 | 72.09 µs – 75.58 µs | 0.15 ns per pixel inside |
| `std.roi.statistics`, rotated rectangle 800×600 at 30°, on 1000×1000 | 342.87 µs – 354.23 µs | 0.74 ns per pixel inside |
| `std.roi.mask`, rotated rectangle 800×600 at 30°, on 1000×1000 | 97.74 µs – 100.05 µs | 0.21 ns per pixel inside |
| `std.roi.statistics`, circle r = 400 (256 vertices), on 1000×1000 | 695.15 µs – 713.15 µs | 1.42 ns per pixel inside |
| `std.roi.mask`, circle r = 400 (256 vertices), on 1000×1000 | 444.04 µs – 446.79 µs | 0.89 ns per pixel inside |
| `std.roi.statistics`, annulus r = 200–400 (extension, two contours), on 1000×1000 | 957.52 µs – 1.00 ms | 2.64 ns per pixel inside |
| `std.roi.mask`, annulus r = 200–400 (extension, two contours), on 1000×1000 | 822.30 µs – 1.17 ms | 2.18 ns per pixel inside |
| `std.fixture.locate` on 160×160 | 54.68 µs – 54.72 µs | 623 foreground pixels; 2.14 ns per image pixel |
| `std.fixture.locate` on 1000×1000 | 2.03 ms – 2.06 ms | 62399 foreground pixels; 2.03 ns per image pixel |
| `std.transform.apply_point` (one node) | 640 ns – 658 ns |  |
| `std.transform.compose` (one node) | 943 ns – 967 ns |  |
| `std.transform.invert` (one node) | 861 ns – 863 ns |  |
| `std.roi.place`, circle of 256 vertices through a static fixture | 110.06 µs – 110.81 µs | includes the conversion of the circle to a region |
| `std.roi.place`, rectangle (4 vertices) through a static fixture | 3.10 µs – 3.17 µs | includes the conversion of the rectangle to a region |
| `fixtured-inspection` run, `nominal.pgm` (160×120) | 445.49 µs – 450.86 µs | load (file read), threshold, locate, two calls of 4 nodes, logic |
| `fixtured-inspection` run, `rotated.pgm` (160×120) | 448.62 µs – 450.22 µs | load (file read), threshold, locate, two calls of 4 nodes, logic |

Reading the figures:

- **Rasterization** is linear in the pixels covered. A mask costs 0.15–0.9
  ns per covered pixel for 4- to 256-vertex outlines: it writes spans, and
  regions are turned into row spans first (`Raster`), never into a
  full-image intermediate. `std.roi.statistics` also reads every covered
  pixel and is slower than writing a mask. Contours with many edges cost
  more per pixel (the circle, the annulus with 512 edges); see the
  rasterizer change below.
- **Localization** (`std.fixture.locate`) reads the image three times
  (count, second moments, skew): about 2 ns per image pixel, independent of
  the size of the part.
- **Transforms** on single values cost about as much as the engine's
  handling of one node (0.6–1 µs in total).
- **Geometry with many vertices is slow**: `std.roi.place` costs about
  0.42 µs per vertex (110 µs for 256 vertices, 3 µs for 4). Regions are
  ordinary structured values (`std.polygon` of `std.point2d` structures,
  ADR 0024); building and converting them per vertex dominates, not the
  arithmetic. In the demonstration this is most of the run: `ov bench`
  (2000 runs, `nominal.pgm`) gives medians of 200 µs for `ring` (an annulus
  of 2 × 256 vertices, placed and rasterized), 12 µs for `block` (4
  vertices), 42 µs for `locate`, 29 µs for `threshold` and 125 µs of engine
  overhead, which includes converting the region variables to
  `std.region` in every run. Not broken down further; a compact
  representation of regions or converting configuration variables once per
  plan would remove most of it. Recorded as an open performance issue;
  measured per vertex count below.

### Regions of 4 to 10 000 vertices (M4 closure)

```sh
cargo run --release -p ov-cli --example region_bench
```

Same container type as above, at `907fad4` plus the benchmark program and
the rasterizer change described below. A regular polygon of radius 400
around (500, 500); workflow rows include the engine's cost of a node
(0.5–0.7 µs). Median of 50 to 20 000 runs; lowest – highest median of
three invocations; the last column is the middle median divided by the
vertices. This table is the regression baseline for region work: compare
a new run of the program on the same kind of machine with it.

| Vertices | Measure | Median: lowest – highest | Per vertex |
| ---: | --- | ---: | ---: |
| 4 | polygon literal → value (direct, `value_from_literal`) | 1.17 µs – 1.22 µs | 302.5 ns |
| 4 | polygon value → literal (direct, `literal_from_value`) | 1.10 µs – 1.22 µs | 277.5 ns |
| 4 | region overlay (direct, `overlays_of`) | 222 ns – 223 ns | 55.5 ns |
| 4 | region overlay through a placement (direct, `Placement::place`) | 90 ns – 90 ns | 22.5 ns |
| 4 | `std.roi.properties` (polygon converted to a region, read, area) | 1.84 µs – 1.88 µs | 467.5 ns |
| 4 | `std.roi.place` through a static fixture | 3.16 µs – 3.21 µs | 795.0 ns |
| 4 | `std.roi.statistics` on 1000×1000 (rasterising ≈ 0.5 Mpx) | 242.93 µs – 246.05 µs | 60880.0 ns |
| 256 | polygon literal → value (direct, `value_from_literal`) | 72.41 µs – 74.77 µs | 284.0 ns |
| 256 | polygon value → literal (direct, `literal_from_value`) | 78.72 µs – 83.13 µs | 310.8 ns |
| 256 | region overlay (direct, `overlays_of`) | 4.18 µs – 4.20 µs | 16.3 ns |
| 256 | region overlay through a placement (direct, `Placement::place`) | 267 ns – 267 ns | 1.0 ns |
| 256 | `std.roi.properties` (polygon converted to a region, read, area) | 50.19 µs – 50.39 µs | 196.4 ns |
| 256 | `std.roi.place` through a static fixture | 111.32 µs – 111.72 µs | 434.9 ns |
| 256 | `std.roi.statistics` on 1000×1000 (rasterising ≈ 0.5 Mpx) | 437.49 µs – 447.52 µs | 1740.7 ns |
| 1024 | polygon literal → value (direct, `value_from_literal`) | 289.73 µs – 299.13 µs | 285.2 ns |
| 1024 | polygon value → literal (direct, `literal_from_value`) | 320.61 µs – 343.59 µs | 314.7 ns |
| 1024 | region overlay (direct, `overlays_of`) | 15.76 µs – 15.78 µs | 15.4 ns |
| 1024 | region overlay through a placement (direct, `Placement::place`) | 763 ns – 764 ns | 0.7 ns |
| 1024 | `std.roi.properties` (polygon converted to a region, read, area) | 188.11 µs – 188.40 µs | 184.0 ns |
| 1024 | `std.roi.place` through a static fixture | 425.93 µs – 436.52 µs | 423.0 ns |
| 1024 | `std.roi.statistics` on 1000×1000 (rasterising ≈ 0.5 Mpx) | 714.84 µs – 734.81 µs | 701.2 ns |
| 10000 | polygon literal → value (direct, `value_from_literal`) | 3.38 ms – 3.47 ms | 346.0 ns |
| 10000 | polygon value → literal (direct, `literal_from_value`) | 4.90 ms – 5.27 ms | 525.0 ns |
| 10000 | region overlay (direct, `overlays_of`) | 163.74 µs – 165.15 µs | 16.4 ns |
| 10000 | region overlay through a placement (direct, `Placement::place`) | 6.61 µs – 6.62 µs | 0.7 ns |
| 10000 | `std.roi.properties` (polygon converted to a region, read, area) | 2.00 ms – 2.04 ms | 204.0 ns |
| 10000 | `std.roi.place` through a static fixture | 4.60 ms – 6.17 ms | 463.0 ns |
| 10000 | `std.roi.statistics` on 1000×1000 (rasterising ≈ 0.5 Mpx) | 2.97 ms – 3.04 ms | 300.0 ns |

Findings:

- **The per-vertex cost is the structured value, not the geometry.**
  Building a polygon value from its literal costs 280–350 ns per vertex,
  the reverse 280–530 ns; converting a polygon to a region and reading it
  (`std.roi.properties`) 180–200 ns; placing it (`std.roi.place`: read,
  map, build the result) 420–460 ns. The arithmetic itself is below 1 ns
  per vertex (`Placement::place` maps a drawn region at 0.7 ns per vertex),
  and drawing an overlay costs 15 ns per vertex. Each vertex is a
  `std.point2d` structure with three fields, its own allocation and a frame
  string; a region is built and taken apart field by field.
- **Rasterizing was quadratic in the edges, and is no longer.** Every
  pixel row tested every edge, so `std.roi.statistics` with 10 000
  vertices took 14.2 ms (one invocation before the change; 1.42 µs per
  vertex), of which only about 2 ms was value handling. The scanline now
  keeps an active-edge list (each edge is looked at only in the rows it
  spans), with the same crossing test and formula, so the spans are
  identical: std `rasterizing_agrees_with_the_point_test_pixel_by_pixel`
  compares it with the even-odd point test at every pixel centre. After the
  change: 3.0 ms for 10 000 vertices, 0.72 ms for 1 024 (1.87 ms before);
  in `m4_bench` the 256-vertex circle went from 0.70 to 0.41 ms and the
  annulus from 0.96 to 0.40 ms for `std.roi.statistics`.
- **Compact geometry storage is deferred.** A packed representation of
  vertex lists (an opaque value holding `[f64]`) would remove most of the
  remaining cost, but every region node, conversion, overlay, literal form,
  value summary and the expression language read regions as structured
  values today (ADR 0024), so it is a type-system change, not a local one.
  Not justified by the figures: a 256-vertex region costs about 0.1 ms to
  place, well under the image work around it; regions of thousands of
  vertices (traced contours) will come with M6 and are the point to decide
  it. A cheaper step first would be to convert configuration variables to
  their target type once per plan instead of once per run.

### Memory

Peak resident set size of `ov run` (release), read with `getrusage` of the
child process. The image is a synthetic 4000 × 4000 gray PGM (16 MB, 15.3
MiB) with the demonstration's part scaled by 40, inspected with regions and
a calibration scaled to match (block 400 × 400 px, ring 1120–1360 px).

| Run | Peak RSS |
| --- | ---: |
| `ov nodes --json` (process, registry, no workflow) | 13.1 MiB |
| `fixtured-inspection`, `nominal.pgm` (160 × 120) | 13.1 MiB |
| Load the 4000 × 4000 image only | 37.7 MiB |
| The whole inspection of it (load, threshold, locate, two regions) | 38.6 MiB |

The inspection raises the peak by 0.9 MiB over loading the image alone,
although `threshold` produces a second full-size image: the peak is set by
loading, and the measurement nodes allocate per row of the region (spans),
not per pixel of the image. The run returns the pass/fail result in
completed state (`part_pixels` 998 400, `block_area` 1.00 mm² with 2.5 µm
pixels). Not measured: allocation counts, the desktop's preview encoding of
large images, repeated runs in one session (the session's image store is
released when the next run finishes, see [editing-session.md](editing-session.md#images)).

## Milestone 5 (image viewer)

Machine: a Linux cloud container (Intel Xeon @ 2.30 GHz, 4 cores, 15 GB),
release profile; not comparable with the tables above.

```sh
cargo run --release -p ov-cli --example viewer_bench
```

What the backend spends to send an image to the viewer, median of 5–31
repetitions. Synthetic images; the cost depends on size and format, not
content. Until M5 the viewer fetched one preview of at most 4096 pixels
(columns "max 4096"); since ADR 0027 it fetches an overview of at most 1024
pixels and then 512 × 512-pixel tiles of what is visible.

| Image | Format | Source | Preview (max 4096) | Bytes | Preview (max 1024) | Bytes |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 1920×1200 | Gray8 | 2.2 MiB | 4.7 ms | 8.8 MiB | 1.2 ms | 2.2 MiB |
| 1920×1200 | Rgb8 | 6.6 MiB | 5.0 ms | 8.8 MiB | 1.2 ms | 2.2 MiB |
| 4096×3000 | Gray8 | 11.7 MiB | 39.6 ms | 46.9 MiB | 1.5 ms | 2.9 MiB |
| 4096×3000 | Rgb8 | 35.2 MiB | 43.5 ms | 46.9 MiB | 1.8 ms | 2.9 MiB |
| 6000×4000 | Gray8 | 22.9 MiB | 12.2 ms | 22.9 MiB | 1.3 ms | 2.5 MiB |
| 6000×4000 | Rgb8 | 68.7 MiB | 19.5 ms | 22.9 MiB | 1.8 ms | 2.5 MiB |
| 8192×8192 | Gray8 | 64.0 MiB | 53.1 ms | 64.0 MiB | 2.1 ms | 4.0 MiB |
| 8192×8192 | Rgb8 | 192.0 MiB | 69.2 ms | 64.0 MiB | 2.6 ms | 4.0 MiB |

| Image | Format | Tile, level 0 | Bytes | Tile, level 2 | Bytes |
| --- | --- | ---: | ---: | ---: | ---: |
| 1920×1200 | Gray8 | 0.01 ms | 256 KiB | 3.20 ms | 141 KiB |
| 1920×1200 | Rgb8 | 0.03 ms | 768 KiB | 5.44 ms | 422 KiB |
| 4096×3000 | Gray8 | 0.01 ms | 256 KiB | 5.80 ms | 256 KiB |
| 4096×3000 | Rgb8 | 0.06 ms | 768 KiB | 10.81 ms | 768 KiB |
| 6000×4000 | Gray8 | 0.01 ms | 256 KiB | 5.86 ms | 256 KiB |
| 6000×4000 | Rgb8 | 0.03 ms | 768 KiB | 10.80 ms | 768 KiB |
| 8192×8192 | Gray8 | 0.02 ms | 256 KiB | 5.91 ms | 256 KiB |
| 8192×8192 | Rgb8 | 0.07 ms | 768 KiB | 10.79 ms | 768 KiB |

Reading the tables:

- The 4096 preview of 6000×4000 is cheaper than that of 4096×3000 because
  6000 needs a reduction factor of 2 (3000 × 2000 output) while 4096 fits
  unreduced; the old preview's size jumped with the integer factor.
- The first frame of any image now costs at most ~2.6 ms and 4 MiB on the
  backend, against up to 69 ms and 64 MiB before.
- A level-0 tile is a row copy (~0.01–0.07 ms). A level-2 tile averages
  2048² source pixels and costs 3–11 ms; level-1 and deeper tiles are only
  fetched when the view is zoomed out below 50 % on images whose overview is
  too coarse, i.e. images larger than ~2048 pixels.
- Not measured here: the web view's receive, decode and draw time per tile,
  and the time from opening a large image to its first frame in the
  application. The Windows e2e runs on CI hardware whose timings vary; no
  figure from it is recorded yet.

### The vision-studio demonstration

Same machine as above (Linux cloud container, Intel Xeon @ 2.30 GHz,
4 cores), release build, measured on 2026-12-09.

```sh
cd examples/vision-studio
../../target/release/ov bench part_check.ovflow.json -i image_path=nominal.pgm --iterations 2000 --warmup 200
```

One run of `part_check` on the 160 × 120 nominal part (medians):

| Node | Median |
| --- | ---: |
| `load` (a 19 KB PGM) | 0.004 ms |
| `mask` | 0.023 ms |
| `locate` | 0.040 ms |
| `block` (the `measure` function) | 0.011 ms |
| `ring` (the `measure` function; the annulus is rasterized) | 0.153 ms |
| three `std.draw` nodes and `pass` | < 0.001 ms each |
| engine overhead | 0.118 ms |
| **total** | **0.357 ms** |

Parsing the document took 0.078 ms and validating and planning it 0.067 ms
(medians, once per document, not per run).

The whole batch over the nine samples of `parts.ovdata.json`, as a process
(`ov batch … --json`, started 23 times from a Python script, the first two
discarded): median 8.67 ms wall-clock (5.50–9.17 ms), process start,
compilation and report included. The largest resident set of those
processes was 13.4 MiB (`getrusage` of the children). A batch keeps only the
published outputs per sample, not images or traces.

### Milestone 5 workloads on Windows (2026-12-09)

Machine: Intel Core Ultra 7 356H (16 cores, 16 logical processors), 31 GiB,
Windows 11 Pro 10.0.26300, on mains power, other applications open; release
profile. Not comparable with the Linux container figures above.

```sh
cargo run --release -p ov-cli --example m5_bench
```

Medians (11–2001 repetitions, see the source). Synthetic images; the
dataset and the workflow are those of `examples/vision-studio`.

#### Histograms and profiles

| Image | Format | Histogram, whole | Histogram, 256×256 | Profile, 1000 px |
| --- | --- | ---: | ---: | ---: |
| 1920×1200 | Gray8 | 1.26 ms | 38.3 µs | 69.1 µs |
| 1920×1200 | Rgb8 | 2.46 ms | 65.4 µs | 59.9 µs |
| 6000×4000 | Gray8 | 12.00 ms | 33.9 µs | 62.4 µs |
| 6000×4000 | Rgb8 | 27.78 ms | 77.7 µs | 65.7 µs |

#### Dataset thumbnails (256 px, reading and decoding the PGM file included)

| Image | File | Thumbnail |
| --- | ---: | ---: |
| 1920×1200 Gray8 | 2.2 MiB | 1.62 ms |
| 6000×4000 Gray8 | 22.9 MiB | 17.24 ms |

#### Overlays: placing into another frame and the bytes sent

| Primitives | Place (`place_overlays`) | Serialize | JSON bytes |
| ---: | ---: | ---: | ---: |
| 10 | 0.6 µs | 1.4 µs | 0.9 KiB |
| 100 | 3.8 µs | 12.2 µs | 9.0 KiB |
| 1000 | 65.9 µs | 150.1 µs | 93.5 KiB |
| 10000 | 718.2 µs | 1.88 ms | 973.9 KiB |

#### Debugger overhead (`part_check`, nominal part, session run and result)

| Run | Median |
| --- | ---: |
| without debugger | 857.1 µs |
| with `DebugControl`, no breakpoints | 857.0 µs |

#### Batch overhead (`parts.ovdata.json`, 9 samples, in process)

| | Median |
| --- | ---: |
| whole batch (`begin_batch` + `execute`) | 3.56 ms |
| per sample in the batch | 395.4 µs |
| sum of single runs of the same samples (medians) | 5.31 ms |

Reading the tables:

- A whole-image histogram is linear in the pixels (14 ms for 24 Mpx grey);
  a region or a profile costs well under 0.1 ms, independent of the image.
- A thumbnail is dominated by reading and decoding the file: 1.3 ms for a
  2.2 MiB PGM, 14 ms for 22.9 MiB. The desktop asks for thumbnails only for
  rows scrolled into view and keeps at most 2000 (80 px), so a dataset is
  never held at full resolution.
- Overlays scale linearly: 10 000 closed polylines are placed in 0.7 ms and
  serialized in ~1.7–1.9 ms to ~1 MiB of JSON.
- Running under the debugger without breakpoints costs nothing measurable
  (857.1 against 857.0 µs; earlier, shorter runs differed by ±7 % in either
  direction, which is the noise of this machine).
- A batch costs less per sample (0.40 ms) than single session runs
  (5.31 ms for the nine samples, 0.59 ms each), because it keeps only the
  published outputs and no images, trace or result view.
- `ov batch … --json` over the nine samples as a process (Windows
  PowerShell 5.1 starting `target/release/ov.exe`, 12 runs, the first two
  discarded): 14.7–19.7 ms wall-clock including process start; peak working
  set 8.5–8.7 MiB (`Process.PeakWorkingSet64`, polled until exit, so a
  lower bound).
- In the built **debug** application (`e2e/large-image.mjs`, same machine):
  run click to the first frame of a 6000×4000 image, loading the 24 MB PGM
  included, 411 ms; `1` (100 %) to the visible tiles drawn, 64 ms.

#### Raster overlays and linked views (release, `m5_bench`)

Synthetic images: a mask with a centred block (Gray8, one colour), a float
field rising along x (Gray32F, the heat colour map over its own range).

| Image | Colour a mask | Colour a heat-map field | Render a mask into the image | Coloured preview, 2048 px (bytes) | Read one value |
| --- | ---: | ---: | ---: | ---: | ---: |
| 640×480 | 341.6 µs | 1.84 ms | 192.9 µs | 846.0 µs (1.2 MiB) | 0.1 µs |
| 1920×1200 | 2.50 ms | 14.12 ms | 2.88 ms | 6.66 ms (8.8 MiB) | 0.1 µs |
| 4096×3000 | 13.56 ms | 73.95 ms | 14.50 ms | 8.80 ms (11.7 MiB) | 0.1 µs |
| 6000×4000 | 26.48 ms | 146.81 ms | 29.58 ms | 7.96 ms (10.2 MiB) | 0.1 µs |

| Linking views | Median |
| --- | ---: |
| `relate` (same acquisition, half resolution) | 0.1 µs |
| `raster_overlays` example run, warm (160×120, rasters stored) | 417.3 µs |

These figures follow a change made because of the first measurement:
colouring went pixel by pixel through the colour map (6000×4000: mask
111 ms, field 505 ms). Now an 8-bit raster is coloured through a table of
its 256 values (identical colours) and a field with a gradient through a
table of 4096 steps over its range (a colour differs from the exact one by
at most one 8-bit level; `a_field_is_coloured_within_one_level_of_its_exact_colour`):
mask 4.2×, field 3.4× faster. The coloured preview sent to the viewer is at
most 2048 px on its longest side, so its size stops growing above that.

#### The desktop application (`e2e/measure-desktop.mjs`)

Same machine, **debug** build of the application (unoptimised backend),
2026-12-09. Times in the page are taken with `performance.now` around the
event handler and the canvas drawing it causes; they do not include the
GPU compositing of the frame. Examples `raster-overlays` (its part
resampled to 4096×3000) and `inspection-outcomes` with its dataset.

| Desktop measurement | Value |
| --- | ---: |
| Run of `raster_overlays` on 4096×3000 (3 rasters stored), click to "completed" (polled every 50 ms) | 2520 ms (engine 951 ms) |
| Mask layer of 4096×3000 shown: toggle to bitmap drawn (preview ≤ 2048 px fetched and decoded) | 285 ms |
| One zoom step with the mask layer drawn (median / p90 of 30) | 3.2 ms / 4.0 ms |
| One pan step (median / p90 of 30) | 1.2 ms / 1.7 ms |
| Frame interval, one zoom step per animation frame (median / p90 of 60) | 16.7 ms / 16.9 ms (60 frames/s, the display's rate) |
| Click hit-testing the overlays (pointer release handler; median / p90 of 20) | 0.1 ms / 0.1 ms |
| One zoom step of two linked panes, both repainted (median / p90 of 20) | 3.5 ms / 8.5 ms |
| Switching samples: arrow key to the next sample selected and its run finished (160×120; median / p90 of 12) | 36.4 ms / 37.7 ms |
| Memory afterwards: application process (working set / private) | 290 / 256 MiB |
| Memory afterwards: 7 WebView2 processes (working set / private) | 785 / 504 MiB |
| JavaScript heap of the page (used / total) | 13 / 25 MiB |

The run's wall time is mostly the debug build: the engine itself reports
951 ms in debug for what the release benchmark runs at 160×120 in 0.4 ms;
no release build of the application was measured. Zooming and panning stay
well inside one frame at 4096×3000 with a raster layer, and linking a
second pane roughly doubles the cost of a step only at the tail.

Not measured (no figure is claimed): ROI manipulation as a separate
workload (it shares the pointer path of the steps above), the GPU time of
compositing, a release build of the application, and Linux or macOS. Bounds are by design,
not measurement: the tile cache is an LRU of 256 MiB, pinned images are at
most 16 and 1 GiB and share pixels with the run that made them (no copy),
a batch keeps no images.

## Compact geometry investigation (M6)

`crates/ov-cli/examples/geometry_bench.rs` (release, the Windows development
machine, 2026-12-10; median of 5–2 000 repetitions). It compares today's
`std.polygon` (a `List<std.point2d>` of structure values) with packed
coordinates (`Arc<[f64]>` and one frame name). The packed column is a
baseline for comparison, not an implementation. Bytes per vertex are
estimated from type sizes and allocations, not measured with an allocator.
Decision: [ADR 0039](adr/0039-compact-geometry.md).

| Vertices | Build values | Build values, shared frame | Build packed | Read values | Read packed | Transform values (node) | Transform packed | JSON summary values | Overlay values | Bytes/vertex values | Bytes/vertex packed |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 100 | 29.4 µs | 28.5 µs | 200 ns | 800 ns | 100 ns | 36.2 µs | 200 ns | 22.5 µs | 40.3 µs | 285 | 16 |
| 1000 | 338.6 µs | 299.4 µs | 800 ns | 8.3 µs | 900 ns | 329.1 µs | 1.1 µs | 22.0 µs | 398.7 µs | 285 | 16 |
| 10000 | 3.28 ms | 3.06 ms | 6.6 µs | 78.2 µs | 8.8 µs | 3.37 ms | 11.0 µs | 23.7 µs | 4.72 ms | 285 | 16 |
| 100000 | 43.77 ms | 36.04 ms | 365.9 µs | 2.09 ms | 91.2 µs | 51.01 ms | 358.3 µs | 23.2 µs | 56.46 ms | 285 | 16 |

| 10 000 outlines × 32 vertices | Build values | Build packed | Overlays values |
| --- | --- | --- | --- |
| list of polygons | 141.49 ms | 1.23 ms | 13.55 ms |

The JSON summary is constant because lists are cut to `SUMMARY_LIST_LIMIT`
(64) items. The transform column runs the `std.transform.apply_polygon`
node, including its per-call overhead.

### The gate on real workflows (M6-G)

`crates/ov-cli/examples/geometry_gate.rs` (Windows 11, release,
2026-12-10; medians). Before packed storage: construction 10–27 % of the
runs and 20 % at 4096 × 3000 with 1000 parts (66 ms, 52 MiB, 752 000
values). After (ADR 0039 amendment):

| Workload | Run | Nodes | Construction | Reading | Transforms | Overlays | Serialization | Retained |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| precision measurement (calipers, 64 profiles, fits) | 1.24 ms | 1.13 ms | 370 µs (29.8 %) | 29 µs (2.3 %) | 0 µs (0.0 %) | 101 µs (8.1 %) | 1.26 ms (101.5 %) | 503.6 KiB, 13778 values |
| edge localization (pattern model, fixture transforms) | 22.62 ms | 22.57 ms | 26 µs (0.1 %) | 1 µs (0.0 %) | 0 µs (0.0 %) | 12 µs (0.1 %) | 37 µs (0.2 %) | 33.1 KiB, 482 values |
| pattern training (model) | 75 µs | 73 µs | 1 µs (1.6 %) | 0 µs (0.1 %) | 0 µs (0.0 %) | 0 µs (0.4 %) | 2 µs (3.2 %) | 1.5 KiB, 21 values |
| fixtured inspection (repeated transforms) | 418 µs | 368 µs | 4 µs (1.1 %) | 1 µs (0.2 %) | 0 µs (0.0 %) | 9 µs (2.1 %) | 52 µs (12.5 %) | 11.1 KiB, 32 values |
| multi-component (contours, blobs) | 1.25 ms | 1.06 ms | 14 µs (1.1 %) | 2 µs (0.2 %) | 0 µs (0.0 %) | 70 µs (5.6 %) | 262 µs (20.9 %) | 28.6 KiB, 205 values |
| multi-component, 4096 × 3000, 1000 parts | 291.54 ms | 233.63 ms | 4.31 ms (1.5 %) | 782 µs (0.3 %) | 0 µs (0.0 %) | 26.27 ms (9.0 %) | 4.57 ms (1.6 %) | 7200.6 KiB, 48013 values |

Construction is the rebuild of every top-level output by the public
constructors (shared parts once); serialization is `serde_json` of every
output (bounded summaries) and happens only when a result is reported.
`geometry_bench` builds its values itself, unpacked, so its build and
read columns are unchanged in kind; its transform column now produces
packed polygons (26.6 ms instead of 51 ms for 100 000 vertices in the
rerun, whose other columns varied up to twofold against the first run on
the same machine).

## Pattern matching (M6-F)

`crates/ov-opencv/examples/pattern_bench.rs` compares the exhaustive and
pyramid searches of `opencv.imgproc.find_pattern`, on 400 × 300 and 4K
(3840 × 2160) images. It also times one direct `cv::matchTemplate` call.
The tables are in [pattern-matching.md](pattern-matching.md#performance)
(release build, Windows 11, OpenCV 4.14.0, 2026-12-10).

| Case | Result |
| --- | --- |
| example image, −90…90° | 1 626 ms exhaustive against 73 ms with the pyramid |
| 4K, narrow range (10…14°) | 3 577 ms exhaustive against 99 ms with the pyramid |
| 4K, full turn (all four parts found) | 3 774 ms at the automatic two levels, 652 ms with three |

### Edge matching (`std.pattern.find_shape`)

`crates/ov-opencv/examples/matcher_eval.rs` (Intel Core Ultra 7 356H,
16 logical processors, Windows 11, release, OpenCV 4.14.0, 2026-12-10;
full turn, one call including model preparation, median of the trials).
Accuracy per condition: [pattern-matching.md](pattern-matching.md#edge-matching-systematic-evaluation).

| Image | find_shape | find_pattern (NCC) |
| --- | --- | --- |
| 640 × 480 | 29 ms | 155 ms |
| 1920 × 1200 | 167 ms | 1 135 ms |
| 4096 × 3000 | 929 ms | 5 255 ms |
| 640 × 480, scale 0.85–1.15 | 93 ms | 649 ms |

Before its coarse level ran on several threads, `find_shape` took 162 ms
at 640 × 480 and 6 873 ms at 4096 × 3000 (single thread).

## Industrial inspection (M6-H)

`crates/ov-cli/examples/inspection_bench.rs`: the demonstration of
`examples/industrial-inspection` (20 elements: pattern localisation,
fixture, circle and line fits, gaps, bead, presence, surface, code
reading) at three image sizes, by stage, cold and warm, with the
process's peak working set. Intel Core Ultra 7 356H (16 logical
processors), 31.4 GiB, Windows 11, release, diagnostics off, 2026-12-10.
Full table: [the example's README](../examples/industrial-inspection/README.md#performance).

| Image | Cold run | Warm run (median) | Slowest warm | Peak working set | Before M6-I (warm, peak) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 640 × 480 | 43.1 ms | 27.5 ms | 28.7 ms | 16.9 MiB | 28.3 ms, 19.9 MiB |
| 1920 × 1200 | 71.8 ms | 53.3 ms | 60.5 ms | 28.2 MiB | 102.9 ms, 65.8 MiB |
| 4096 × 3000 | 226.2 ms | 210.3 ms | 217.2 ms | 73.8 MiB | 474.3 ms, 294.1 MiB |

M6-I restricted the two tools that read a zone to that zone: the surface
inspection works on the bounding box of its care mask (exactly the same
outputs, tested), and the code is read in a crop of the placed label zone
(`std.roi.place` → `std.roi.properties` → `std.image.crop`, the frame
mapping kept; decoded content identical on all 12 images, corners within
0.11 px). Surface 192 → 10 ms and code reading 95 → 0.1 ms at 4096 × 3000.
What grows with the image now is the pattern search over the whole image
(19 → 190 ms), the zone mask and loading: restricting the search to a
region is an M9 target, measured here. At `full` diagnostics the warm
runs are 22.9, 54.0 and 214.3 ms. The model is trained in every run
(about 1 ms); a synthetic part on a uniform canvas says nothing about
production cycle times.

### Diagnostic levels (ADR 0045)

`geometry_gate` on precision measurement (Windows, release): at `off`
the run takes 1.03 ms instead of 1.27 ms, the retained values 68 KiB
instead of 504 KiB, their serialization 0.19 ms instead of 1.34 ms; the
14 published outputs are identical.


## Feature detection and matching (M6-I)

`cargo run --release -p ov-opencv --features native --example
features_bench` (Windows 11, Intel Core Ultra 7 356H, OpenCV 4.14.0,
2026-12-10). A textured synthetic gray8 image (24-pixel blocks of random
levels with noise; far more keypoints than a machined part gives); median
of five runs. Matching is exact (`std.features.match`) of the strongest
2 000 descriptors of each image against those of the image turned by 10°,
selected with `std.features.select`: matching every keypoint of a 4K image
is refused by the comparison limit (`too-many-comparisons`, 17 233 ×
20 545 descriptors at 1920 × 1200), which is the guard working, so a
workflow selects first or uses FLANN (`opencv.flann.match`).

| Image | Detector | Keypoints | Detect (ms) | Match 2 000 against turned (ms) |
| --- | --- | ---: | ---: | ---: |
| 640 × 480 | ORB | 500 | 7.4 | 6.0 |
| 640 × 480 | SIFT | 977 | 25.3 | 60.2 |
| 640 × 480 | AKAZE | 1662 | 25.5 | 99.0 |
| 640 × 480 | BRISK | 1902 | 35.4 | 118.8 |
| 640 × 480 | FAST | 861 | 1.2 | — |
| 640 × 480 | Corners | 100 | 3.5 | — |
| 1920 × 1200 | ORB | 500 | 22.9 | 4.8 |
| 1920 × 1200 | SIFT | 7790 | 149.0 | 228.6 |
| 1920 × 1200 | AKAZE | 17233 | 194.1 | 140.9 |
| 1920 × 1200 | BRISK | 17906 | 237.4 | 128.4 |
| 1920 × 1200 | FAST | 6652 | 9.9 | — |
| 1920 × 1200 | Corners | 100 | 26.8 | — |
| 4096 × 3000 | ORB | 500 | 105.3 | 4.8 |
| 4096 × 3000 | SIFT | 42667 | 786.1 | 230.5 |
| 4096 × 3000 | AKAZE | 104818 | 1046.1 | 126.7 |
| 4096 × 3000 | BRISK | 102958 | 1432.6 | 127.9 |
| 4096 × 3000 | FAST | 36030 | 62.1 | — |
| 4096 × 3000 | Corners | 100 | 135.9 | — |

ORB and Corners stop at their default counts (500, 100); the others find
every keypoint of this deliberately busy texture. On 4K images, detection
on a region (the `mask` input) or a reduced pyramid level is the practical
route; SIFT, AKAZE and BRISK over a whole 4K image take about a second.
Synthetic workload on one machine, not a production cycle time.

## Tensors (M6.5-A)

`cargo run --release -p ov-std --example tensor_bench` on Windows 11,
Intel Core Ultra 7 356H, 2026-12-11. RGB images with pseudo-random pixels;
each figure is the median of 21, 11 and 5 repetitions for the three sizes
(one unmeasured run first). "Result memory" is the size of the result's
elements; a view adds none. Single-threaded, no SIMD: these are the
baseline for M9, not tuned figures. Repeated runs on this machine vary by
up to about a third for the slower rows.

| Image | Step | Time | Result | Result memory |
| --- | --- | ---: | --- | ---: |
| 640×480 | image → tensor, HWC (one copy) | 0.02 ms | u8 [480, 640, 3] | 0.9 MiB |
| 640×480 | image → tensor, NCHW (copy and transpose) | 0.67 ms | u8 [1, 3, 480, 640] | 0.9 MiB |
| 640×480 | cast u8 → f32 (contiguous fast path) | 0.97 ms | f32 [1, 3, 480, 640] | 3.5 MiB |
| 640×480 | cast u8 → f32 of a permuted view (general path) | 4.96 ms | f32 [1, 3, 480, 640] | 3.5 MiB |
| 640×480 | scale and offset (× 1/255) | 1.18 ms | f32 [1, 3, 480, 640] | 3.5 MiB |
| 640×480 | normalise per channel (two broadcast passes) | 5.82 ms | f32 [1, 3, 480, 640] | 3.5 MiB |
| 640×480 | mean per channel (reduce 3 axes) | 5.78 ms | f32 [3] | 0.0 MiB |
| 640×480 | permuted view → contiguous copy | 1.81 ms | u8 [3, 480, 640] | 0.9 MiB |
| 640×480 | f32 tensor → .npy bytes | 0.98 ms | 3686528 bytes | 3.5 MiB |
| 640×480 | .npy bytes → tensor | 1.15 ms | f32 [1, 3, 480, 640] | 3.5 MiB |
| 640×480 | HWC u8 tensor → image | 0.24 ms | 640×480 rgb8 | 0.9 MiB |
| 1920×1200 | image → tensor, HWC (one copy) | 1.67 ms | u8 [1200, 1920, 3] | 6.6 MiB |
| 1920×1200 | image → tensor, NCHW (copy and transpose) | 4.77 ms | u8 [1, 3, 1200, 1920] | 6.6 MiB |
| 1920×1200 | cast u8 → f32 (contiguous fast path) | 7.17 ms | f32 [1, 3, 1200, 1920] | 26.4 MiB |
| 1920×1200 | cast u8 → f32 of a permuted view (general path) | 40.04 ms | f32 [1, 3, 1200, 1920] | 26.4 MiB |
| 1920×1200 | scale and offset (× 1/255) | 8.97 ms | f32 [1, 3, 1200, 1920] | 26.4 MiB |
| 1920×1200 | normalise per channel (two broadcast passes) | 48.11 ms | f32 [1, 3, 1200, 1920] | 26.4 MiB |
| 1920×1200 | mean per channel (reduce 3 axes) | 43.88 ms | f32 [3] | 0.0 MiB |
| 1920×1200 | permuted view → contiguous copy | 14.11 ms | u8 [3, 1200, 1920] | 6.6 MiB |
| 1920×1200 | f32 tensor → .npy bytes | 7.55 ms | 27648128 bytes | 26.4 MiB |
| 1920×1200 | .npy bytes → tensor | 9.13 ms | f32 [1, 3, 1200, 1920] | 26.4 MiB |
| 1920×1200 | HWC u8 tensor → image | 2.14 ms | 1920×1200 rgb8 | 6.6 MiB |
| 4096×3000 | image → tensor, HWC (one copy) | 8.45 ms | u8 [3000, 4096, 3] | 35.2 MiB |
| 4096×3000 | image → tensor, NCHW (copy and transpose) | 26.50 ms | u8 [1, 3, 3000, 4096] | 35.2 MiB |
| 4096×3000 | cast u8 → f32 (contiguous fast path) | 37.10 ms | f32 [1, 3, 3000, 4096] | 140.6 MiB |
| 4096×3000 | cast u8 → f32 of a permuted view (general path) | 214.24 ms | f32 [1, 3, 3000, 4096] | 140.6 MiB |
| 4096×3000 | scale and offset (× 1/255) | 47.77 ms | f32 [1, 3, 3000, 4096] | 140.6 MiB |
| 4096×3000 | normalise per channel (two broadcast passes) | 246.06 ms | f32 [1, 3, 3000, 4096] | 140.6 MiB |
| 4096×3000 | mean per channel (reduce 3 axes) | 228.40 ms | f32 [3] | 0.0 MiB |
| 4096×3000 | permuted view → contiguous copy | 85.97 ms | u8 [3, 3000, 4096] | 35.2 MiB |
| 4096×3000 | f32 tensor → .npy bytes | 42.72 ms | 147456128 bytes | 140.6 MiB |
| 4096×3000 | .npy bytes → tensor | 53.91 ms | f32 [1, 3, 3000, 4096] | 140.6 MiB |
| 4096×3000 | HWC u8 tensor → image | 11.79 ms | 4096×3000 rgb8 | 35.2 MiB |
| logits [32, 1000] | softmax over 1000 classes | 0.32 ms | f32 [32, 1000] | 0.1 MiB |
| logits [32, 1000] | top 5 per row | 1.41 ms | f32 [32, 5] | 0.0 MiB |
| logits [32, 1000] | argmax per row | 0.08 ms | i64 [32] | 0.0 MiB |

Before the measurements led to three changes in this increment, the
4096 × 3000 rows took: NCHW conversion 121 ms, contiguous cast 100 ms,
normalisation 440 ms, channel means 738 ms, the general cast 417 ms. The
changes: host buffers are `Arc<Vec<T>>`, so a finished result is
shared without the copy `Arc<[T]>` needs; reductions and casts stream
over the elements instead of first collecting them (590 MB at that size);
contiguous views are walked linearly and HWC → CHW is one planar pass.
What remains slow is anything that walks a non-contiguous view (the
general cast, a broadcast right operand, reductions over several axes):
about 6 ns per element through the generic strided index.


## Inference (M6.5-M)

`node examples/onnx-inference/benchmark.mjs` (release `ov-cli --features
onnx`, ONNX Runtime 1.32.0, CPU execution provider) on Windows 11, Intel
Core Ultra 7 356H, 31 GiB, 2026-12-11. Gray images with two bright
squares generated into a temporary folder. The models are the
**constructed** ONNX fixtures (not trained networks): the figures show the
platform's own costs around ONNX Runtime — preprocessing, session
preparation, decoding, measurement — not the latency of a production
network.

- **Cold run**: a new process, one run with no warm-up: model load and
  session preparation included.
- **Warm**: median and p95 of 50, 20 and 8 runs (by image size) after 3
  unmeasured runs, per stage from `ov bench` node timings:
  preprocessing (image load and tensor nodes), model load (the resource,
  the prepared session is cached by `ai.infer`), inference (the
  `ai.infer` node: ONNX Runtime plus the adapter), decoding and
  measurement (every node after it), engine overhead (run time outside
  nodes).
- **Peak working set** of the `ov` process, sampled every 50 ms by
  PowerShell: a peak shorter than that can be missed.
- Classification and segmentation run the model on the full source
  image; detection letterboxes it to the 64 × 64 model input (source
  resolution distinct from model resolution; threshold 0.15 for these
  images).
- p95 values vary from run to run on this laptop (other processes, CPU
  frequency): the classification row at 1920 × 1200 measured 7.5 ms in
  another run of the same script. Medians are the figures to compare.

| Workload | Source image | Cold run | Warm run (median) | Warm p95 | Preprocessing | Model load | Inference (median / p95) | Decoding and measurement | Engine overhead | Peak working set (MiB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| classification | 640×480 | 60.12 ms | 1.11 ms | 3.03 ms | 0.75 ms | 0.08 ms | 0.25 / 1.93 ms | 0.01 ms | 0.01 ms | 41 |
| segmentation | 640×480 | 42.31 ms | 4.76 ms | 27.83 ms | 0.89 ms | 0.10 ms | 1.64 / 24.99 ms | 1.68 ms | 0.23 ms | 49 |
| detection | 640×480 | 70.36 ms | 0.59 ms | 7.37 ms | 0.26 ms | 0.08 ms | 0.19 / 6.94 ms | 0.03 ms | 0.03 ms | 39 |
| classification | 1920×1200 | 87.59 ms | 11.55 ms | 40.68 ms | 6.00 ms | 0.13 ms | 5.47 / 29.97 ms | 0.01 ms | 0.03 ms | 60 |
| segmentation | 1920×1200 | 77.41 ms | 27.22 ms | 39.35 ms | 6.31 ms | 0.17 ms | 6.37 / 18.37 ms | 13.39 ms | 0.50 ms | 120 |
| detection | 1920×1200 | 41.55 ms | 2.08 ms | 4.59 ms | 1.66 ms | 0.12 ms | 0.21 / 2.07 ms | 0.03 ms | 0.04 ms | 42 |
| classification | 4096×3000 | 91.29 ms | 33.24 ms | 49.28 ms | 29.56 ms | 0.14 ms | 3.23 / 5.86 ms | 0.01 ms | 0.04 ms | 155 |
| segmentation | 4096×3000 | 189.42 ms | 134.07 ms | 174.09 ms | 33.42 ms | 0.18 ms | 27.07 / 32.76 ms | 72.85 ms | 1.13 ms | 473 |
| detection | 4096×3000 | 49.49 ms | 8.51 ms | 13.54 ms | 7.91 ms | 0.16 ms | 0.30 / 5.00 ms | 0.04 ms | 0.05 ms | 61 |

Two workflows on their own images (100 runs after 5):

| Workload | Image | Cold run | Warm run (median) | Warm p95 | Inference (median) | Peak working set (MiB) |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| hybrid A: detect, then measure 4 plates | nominal.pgm | 44.72 ms | 4.99 ms | 8.28 ms | 0.22 ms | 40 |
| anomaly inspection | defect.pgm | 72.13 ms | 0.62 ms | 1.06 ms | 0.28 ms | 38 |

Diagnostic levels (30 runs after 3; results are identical at every level,
`inference_results_do_not_depend_on_the_diagnostic_level`):

| Workload | Diagnostics | Warm run (median) | Warm p95 |
| --- | --- | ---: | ---: |
| hybrid A | off | 2.92 ms | 5.76 ms |
| hybrid A | full | 4.02 ms | 27.41 ms |
| segmentation 1920×1200 | off | 32.27 ms | 42.41 ms |
| segmentation 1920×1200 | full | 30.19 ms | 38.99 ms |

**What changed because of these measurements.** The first run showed
`ai.segment.semantic` taking 296 ms of the 403 ms segmentation run at
4096 × 3000 (about 96 ns per output cell, ten times the inference): it
read the scores through generic elements, allocated a vector per cell and
compared the activation name per cell. It now reads contiguous f32/f64
buffers directly, parses the activation once and reuses one row buffer:
46–57 ms for that node, the whole run 134 ms (results unchanged; every
segmentation suite and test passes). Remaining costs at that size:
preprocessing (load, NCHW conversion, cast and scaling: 33 ms; see the
tensor table above), the decoder's three output images (labels,
confidence, mask) and the blob tools.

**Not measured.** GPU or other accelerators (none available; no figures
are invented), batch sizes above 1, threads other than ONNX Runtime's
default, model and session memory separately from the process working
set, macOS and Linux timings (CI runs the suites there, not this script),
ROI-crop against full-frame inference trade-offs, and trained networks.

## Pretrained models (M6.5 completion)

`node fixtures/pretrained/bench.mjs --iterations 20 --warmup 3` (release
`ov-cli --features onnx`, ONNX Runtime 1.32.0) on Windows 11, Intel Core
Ultra 7 356H, 31 GiB, 2026-12-11, laptop on mains. The workflows and model
resources verified by `fixtures/pretrained/verify.mjs`, on the CC0
photograph `black_cat_sofa.jpg` (1600 × 1200; PP-OCRv5 on a text line;
the anomaly workflow on its 224 × 224 crop). Cold run: a new `ov run`
process, wall time (process start, model load, session preparation, and
for the GPU shader compilation). Warm: `ov bench` median and p95,
diagnostics off; preprocessing is every node before `ai.infer` (image
decoding and the model resource's opening included), inference the
`ai.infer` node, decoding and measurement every node after it.

**What changed because of these measurements.** The first run showed
`ai.model.open` reading and hashing the whole model on every run: 1.1 s
of FCN's 1.8 s (141 MB), 1.5 s of Mask R-CNN's 2.9 s. An opened model is now
kept, bounded, while the identity (size, times) of every file of its
resource is unchanged (`ov-ai/src/resource.rs`; the limit of that check is
in docs/security-review.md). Before:

| Task | Model | Device | Cold run (ms) | Warm median (ms) | Warm p95 (ms) | Preprocessing (ms) | Inference median / p95 (ms) | Decoding and measurement (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| classification | SqueezeNet 1.0 f32 | cpu | 357.4 | 124.1 | 130.1 | 110.9 | 12.4 / 18.3 | 0.33 |
| classification | SqueezeNet 1.0 int8 | cpu | 317.5 | 105.9 | 136.7 | 95.3 | 6.95 / 12.7 | 0.30 |
| classification | SqueezeNet 1.0 f32 | webgpu:0 | 1543.4 | 116.6 | 123.7 | 102.5 | 16.5 / 17.4 | 0.35 |
| detection | SSD-MobileNetV1 f32 | cpu | 2902.3 | 309.3 | 407.6 | 254.7 | 51.1 / 111.9 | 0.15 |
| detection | SSD-MobileNetV1 int8 | cpu | 2085.1 | 156.7 | 218.3 | 110.0 | 41.5 / 63.3 | 0.16 |
| semantic segmentation | FCN ResNet-50 f32 | cpu | 3082.5 | 1782.0 | 2264.9 | 1134.1 | 584.3 / 1050.4 | 29.8 |
| semantic segmentation | FCN ResNet-50 QDQ | cpu | 1601.9 | 931.7 | 1252.5 | 359.0 | 497.3 / 527.5 | 39.0 |
| instance segmentation | Mask R-CNN R-50-FPN f32 | cpu | 4784.4 | 2900.4 | 3076.5 | 1544.4 | 1269.0 / 1394.6 | 65.7 |
| text recognition | PP-OCRv5 mobile rec | cpu | 485.1 | 102.5 | 161.6 | 61.1 | 38.6 / 54.0 | 0.51 |
| anomaly (feature statistics) | SqueezeNet features + diagonal Gaussian score | cpu | 527.6 | 193.2 | 222.0 | 94.8 | 16.4 / 21.9 | 76.2 |

After (the figures to use):

| Task | Model | Device | Cold run (ms) | Warm median (ms) | Warm p95 (ms) | Preprocessing (ms) | Inference median / p95 (ms) | Decoding and measurement (ms) |
| --- | --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| classification | SqueezeNet 1.0 f32 | cpu | 355.6 | 81.8 | 89.8 | 68.8 | 12.4 / 18.1 | 0.29 |
| classification | SqueezeNet 1.0 int8 | cpu | 302.5 | 77.6 | 83.3 | 70.1 | 6.81 / 11.7 | 0.29 |
| classification | SqueezeNet 1.0 f32 | webgpu:0 | 1308.9 | 77.5 | 81.8 | 65.3 | 11.5 / 16.7 | 0.30 |
| detection | SSD-MobileNetV1 f32 | cpu | 2584.5 | 89.2 | 94.2 | 39.2 | 49.1 / 54.7 | 0.13 |
| detection | SSD-MobileNetV1 int8 | cpu | 2006.0 | 70.5 | 82.6 | 37.6 | 32.6 / 39.3 | 0.13 |
| semantic segmentation | FCN ResNet-50 f32 | cpu | 2591.3 | 680.7 | 698.4 | 72.9 | 572.7 / 587.0 | 34.7 |
| semantic segmentation | FCN ResNet-50 QDQ | cpu | 1047.0 | 369.4 | 388.1 | 71.3 | 255.7 / 280.9 | 31.7 |
| instance segmentation | Mask R-CNN R-50-FPN f32 | cpu | 4849.3 | 1395.9 | 1423.3 | 113.9 | 1218.8 / 1240.2 | 58.9 |
| text recognition | PP-OCRv5 mobile rec | cpu | 453.3 | 43.6 | 50.7 | 4.92 | 37.9 / 44.5 | 0.51 |
| anomaly (feature statistics) | SqueezeNet features + diagonal Gaussian score | cpu | 386.7 | 124.4 | 132.6 | 44.2 | 12.3 / 17.3 | 66.5 |

- **Quantised models were measured, not assumed faster.** Here they are:
  SqueezeNet int8 inference 6.8 ms against 12.4 ms, SSD int8 32.6 against
  49.1 ms, FCN QDQ 256 against 573 ms. Their accuracy differences are in
  `fixtures/pretrained/README.md`.
- **GPU (WebGPU on the integrated Intel GPU, ADR 0060).** Only SqueezeNet
  f32 runs entirely there; its inference is 11.5 ms against 12.4 ms on the
  CPU, within run-to-run variation, and the cold run is 1.3 s against
  0.36 s (shader compilation). No speed-up is claimed for this GPU. The
  other models are refused on it (docs/onnxruntime.md).
- Cold runs of the larger models are dominated by reading and verifying
  the model and preparing the session.
- **The 4K segmentation optimisation (M6.5-M) is preserved:**
  `examples/onnx-inference/benchmark.mjs` gives 148–168 ms warm median for
  segmentation at 4096 × 3000 (decoding 79–84 ms) in three runs, against
  134 ms recorded then and 403 ms before the optimisation. A first run in a
  throttled state measured 375 ms; rerun before comparing. With a plugin
  execution provider configured, `ov --json` runs isolated (ADR 0060) and
  that script's peak working set measures the parent process: measure
  memory without the plugin.
- **Not measured.** Other GPUs, batch sizes above 1, thread counts, memory
  per model, Linux and macOS.


### Inspecting large model resources (row 91)

`ov resource inspect --json` (release) on the pretrained resources, same
machine: FCN ResNet-50 (141 MB) 480 ms, peak working set ≥ 144 MiB, 23 KB
of JSON; Mask R-CNN (170 MB) 624 ms, ≥ 179 MiB, 28 KB. The JSON is bounded
(schema, labels, files and checksums; never weights). The whole file is
read once because inspection verifies the recorded SHA-256; memory is
therefore about the model's size. Tensor windows stay bounded at 4096
elements whatever the tensor (ADR 0056).

## Corrective work of the real-world showcase: before and after (M6.5)

The corrections D1 (cell outlines of thin components) and D4 (find-tool
plausibility checks) are in the inner loop of segmentation and
measurement. To measure what they cost, `ov bench --iterations 300 --json`
(release, default features, diagnostics as in the workflow) was run at
4e099e2 (before the corrective work) and at 94abdf4 (after D1–D6, G1, G2,
G6, G8, G12). The binaries were built side by side and run in alternation,
two rounds each; the table keeps the lower median of the two rounds.
Machine: Windows 11, Intel Core Ultra 7 356H, 31 GiB, 2026-12-11.

| Workflow | Node | Before (ms) | After (ms) | Change |
| --- | --- | --- | --- | --- |
| edge_localization | total | 27.833 | 27.563 | −1.0 % |
| | `std.pattern.find_shape` | 27.117 | 26.895 | |
| industrial_inspection | total | 21.375 | 21.410 | +0.2 % |
| | `std.find.line` (top / bottom) | 0.326 / 0.340 | 0.331 / 0.342 | |
| | `std.find.circle` | 0.160 | 0.163 | |
| multi_component | total | 1.417 | 1.405 | −0.8 % |
| | `std.segment.blobs` | 0.446 | 0.451 | |
| precision_measurement | total | 1.188 | 1.181 | −0.6 % |
| | `std.find.circle` | 0.216 | 0.231 | |
| | `std.find.rectangle` | 0.654 | 0.647 | |

Every difference is within the spread between rounds (about ±2 %): the
corrections cost nothing measurable on these workflows. Their images have
no one-pixel structures, so the cell-outline tracer of D1 rarely runs.
On masks that consist mostly of thin lines it does more work than the old
walk; that case is not benchmarked here. `component_inspection` is left
out: without inputs it stops at its first node (0.02 ms), and that
measures nothing.

G11 (an opened model resource kept across runs of one process) was
measured by the showcase on its hybrid workflow, not here.
`ai.model.open` takes 0.55–1.8 ms warm, against 21–23 ms when it was
reopened on every run (showcase `reports/verification`, commit 27cb92d of
the showcase branch).

## Milestone 7: calibration and physical measurement

`cargo run --release -p ov-cli --example m7_bench`, Windows 11, Intel Core
Ultra 7 356H, 31 GiB, 2026-12-12, nothing else running. Single nodes through
the public registry, without an engine around them. *Cold* is the first run
in the process. Percentiles by nearest rank. Simulated pictures of a 9 × 7
board with a distorting lens and noise of 0.5 %.

### M7 at 640 × 480

| Operation | Cold (ms) | Median (ms) | p95 (ms) | Std dev (ms) | Runs |
| --- | ---: | ---: | ---: | ---: | ---: |
| detect a 9 × 7 checkerboard | 40.7 | 39.9 | 40.5 | 0.61 | 40 |
| detect a 9 × 7 circle grid | 6.30 | 6.40 | 6.78 | 0.22 | 40 |
| detect a 9 × 7 ChArUco board | 63.7 | 63.3 | 65.0 | 0.98 | 40 |
| estimate the camera from 10 views | 114.1 | 123.0 | 124.7 | 1.53 | 40 |
| pose of the board from that camera | 2.57 | 2.91 | 3.09 | 0.35 | 40 |
| estimate the plane with that camera | 23.5 | 25.1 | 25.8 | 0.54 | 40 |
| map 1 000 positions to the plane | 0.56 | 0.58 | 0.62 | 0.0749 | 200 |
| diameter from 64 positions, no uncertainty | 0.19 | 0.10 | 0.11 | 0.0153 | 200 |
| the same, linear propagation | 10.6 | 10.6 | 11.0 | 0.37 | 200 |
| the same, Monte Carlo, 10 000 trials | 494.6 | 499.9 | 502.1 | 1.89 | 10 |
| area of a mask (a disc of 0.4 × the height) | 23.8 | 24.1 | 24.6 | 0.88 | 40 |
| compute a rectification table | 23.7 | 0.21 | 0.24 | 0.0208 | 40 |
| rectify with the table | 3.48 | 3.40 | 3.67 | 0.17 | 40 |
| both in one step | 3.20 | 3.47 | 4.00 | 0.26 | 40 |
| rectify a twentieth of it | 4.39 | 0.62 | 0.71 | 0.0606 | 40 |
| undistort the image | 8.54 | 3.60 | 4.35 | 0.34 | 40 |
| undistort 1 000 positions | 0.29 | 0.36 | 0.37 | 0.0344 | 200 |

The rectified image has 549 × 464 pixels.

| From picture to corners on the plane | Median (ms) | RMS error of 64 and 48 mm spans (µm) | Largest (µm) | Corners |
| --- | ---: | ---: | ---: | ---: |
| detect in the raw image, map the positions | 40.8 | 3.28 | 5.36 | 63 |
| rectify the image, detect there | 39.0 | 4.00 | 9.02 | 63 |

### M7 at 1920 × 1200

| Operation | Cold (ms) | Median (ms) | p95 (ms) | Std dev (ms) | Runs |
| --- | ---: | ---: | ---: | ---: | ---: |
| detect a 9 × 7 checkerboard | 61.6 | 63.2 | 64.0 | 0.91 | 40 |
| detect a 9 × 7 circle grid | 38.2 | 39.3 | 40.5 | 0.89 | 40 |
| detect a 9 × 7 ChArUco board | 70.9 | 70.1 | 71.5 | 1.24 | 40 |
| estimate the camera from 10 views | 123.2 | 131.2 | 133.2 | 1.50 | 40 |
| pose of the board from that camera | 2.78 | 2.84 | 3.02 | 0.12 | 40 |
| estimate the plane with that camera | 24.8 | 26.0 | 26.6 | 0.68 | 40 |
| map 1 000 positions to the plane | 0.52 | 0.51 | 0.54 | 0.0570 | 200 |
| diameter from 64 positions, no uncertainty | 0.10 | 0.0981 | 0.11 | 0.0254 | 200 |
| the same, linear propagation | 10.8 | 10.6 | 11.0 | 0.36 | 200 |
| the same, Monte Carlo, 10 000 trials | 487.9 | 489.5 | 494.9 | 2.88 | 10 |
| area of a mask (a disc of 0.4 × the height) | 78.3 | 78.0 | 79.1 | 1.02 | 40 |
| compute a rectification table | 123.5 | 2.10 | 2.60 | 0.33 | 40 |
| rectify with the table | 23.3 | 19.4 | 24.7 | 2.76 | 40 |
| both in one step | 20.7 | 19.3 | 22.1 | 2.18 | 40 |
| rectify a twentieth of it | 26.4 | 4.11 | 4.26 | 0.18 | 40 |
| undistort the image | 55.6 | 20.0 | 24.3 | 3.29 | 40 |
| undistort 1 000 positions | 0.34 | 0.38 | 0.50 | 0.0669 | 200 |

The rectified image has 1642 × 1380 pixels.

| From picture to corners on the plane | Median (ms) | RMS error of 64 and 48 mm spans (µm) | Largest (µm) | Corners |
| --- | ---: | ---: | ---: | ---: |
| detect in the raw image, map the positions | 69.7 | 1.09 | 2.30 | 63 |
| rectify the image, detect there | 84.7 | 1.29 | 2.68 | 63 |

### M7 at 4096 × 3000

| Operation | Cold (ms) | Median (ms) | p95 (ms) | Std dev (ms) | Runs |
| --- | ---: | ---: | ---: | ---: | ---: |
| detect a 9 × 7 checkerboard | 174.2 | 177.1 | 182.3 | 2.51 | 15 |
| detect a 9 × 7 circle grid | 195.6 | 197.3 | 200.4 | 1.81 | 15 |
| detect a 9 × 7 ChArUco board | 186.6 | 183.1 | 188.9 | 2.23 | 15 |
| estimate the camera from 10 views | 129.2 | 137.0 | 140.6 | 1.69 | 15 |
| pose of the board from that camera | 2.48 | 2.86 | 2.99 | 0.26 | 15 |
| estimate the plane with that camera | 27.4 | 26.7 | 27.7 | 0.69 | 15 |
| map 1 000 positions to the plane | 0.57 | 0.56 | 0.59 | 0.0636 | 200 |
| diameter from 64 positions, no uncertainty | 0.12 | 0.10 | 0.11 | 0.0149 | 200 |
| the same, linear propagation | 10.5 | 10.5 | 10.9 | 0.36 | 200 |
| the same, Monte Carlo, 10 000 trials | 481.0 | 488.3 | 490.6 | 3.12 | 10 |
| area of a mask (a disc of 0.4 × the height) | 276.3 | 271.7 | 429.7 | 48.1 | 15 |
| compute a rectification table | 434.4 | 11.6 | 12.6 | 1.23 | 15 |
| rectify with the table | 98.5 | 79.9 | 98.8 | 11.8 | 15 |
| both in one step | 63.6 | 91.9 | 104.3 | 12.7 | 15 |
| rectify a twentieth of it | 38.5 | 6.20 | 8.27 | 0.92 | 15 |
| undistort the image | 317.3 | 108.4 | 117.2 | 18.2 | 15 |
| undistort 1 000 positions | 0.40 | 0.36 | 0.47 | 0.0496 | 200 |

The rectified image has 3508 × 2965 pixels.

| From picture to corners on the plane | Median (ms) | RMS error of 64 and 48 mm spans (µm) | Largest (µm) | Corners |
| --- | ---: | ---: | ---: | ---: |
| detect in the raw image, map the positions | 181.3 | 0.54 | 1.01 | 63 |
| rectify the image, detect there | 276.8 | 0.60 | 1.16 | 63 |

Peak working set of the whole benchmark, which holds its pictures, masks and
cached tables: 24, 95 and 428 MiB for the three sizes.

Whole workflows (`ov bench`, 30 iterations, files read each time), median and
p95: `planar` 0.73 and 0.90 ms; `part_inspection` (640 × 480: pattern search,
holes, slot, width, decisions) 51.9 and 54.0 ms; `real_camera` (thirteen
photographs: detection, camera, validation, straightness) 1.12 and 1.13 s.

What follows from it:

- **Measure in the raw image.** Mapping the found positions is as exact as
  detecting in a rectified image, or a little more so, at every size, and
  faster from 1920 × 1200 on. Mapping 1 000 positions takes 0.5 ms.
- **A rectification table pays off at once**: 434 ms the first time at
  4096 × 3000, then from the cache. Rectifying stays at 80 to 92 ms; a
  twentieth of the area takes 6 ms, so rectify only the region needed.
- **Linear propagation costs about 0.08 ms per input coordinate**, since every
  coordinate is moved and the measurement made again; Monte Carlo with 10 000
  trials costs half a second. Neither depends on the size of the image.
- The area of a mask is computed from every one of its pixels' corners.
- The errors in the last tables are those of simulated pictures. They compare
  two ways to the same result; they are no accuracy of a real set-up.

Not measured: Linux, macOS, several cores, a GPU (nothing here uses one).

### Accuracy over many set-ups

`cargo test -p ov-calib --test robustness -- --nocapture`: positions computed
from a known camera, with seeded noise. Twelve views of a 12 × 9 board. The
last column is the largest error of any of the nine parameters, in units of
its own stated standard uncertainty.

| Camera | Noise (px) | Positions | Residual RMS (px) | fx error (px) | stated (px) | largest error / stated |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| usual | 0.05 | 1222 | 0.068 | 0.03 | 0.16 | 1.3 |
| small image | 0.05 | 1221 | 0.069 | 0.07 | 0.17 | 1.5 |
| large image | 0.05 | 1220 | 0.070 | 0.05 | 0.17 | 1.4 |
| wide angle | 0.05 | 1265 | 0.069 | 0.04 | 0.07 | 2.7 |
| long lens | 0.05 | 1201 | 0.071 | 0.05 | 1.05 | 1.4 |
| principal point 6 % off | 0.05 | 1204 | 0.069 | 0.22 | 0.18 | 1.3 |
| pincushion | 0.05 | 1189 | 0.071 | 0.28 | 0.17 | 2.0 |
| tangential | 0.05 | 1213 | 0.071 | 0.14 | 0.17 | 1.0 |
| far target | 0.05 | 1296 | 0.071 | 0.67 | 0.47 | 1.7 |
| noise 0.5 px | 0.5 | 1222 | 0.686 | 2.22 | 1.65 | 1.3 |
| 40 % not found | 0.05 | 725 | 0.066 | 0.39 | 0.21 | 1.8 |

A circle measured at seven places of a 1280 × 960 image (middle, corners,
sides), through a lens with distortion, from 60 positions with 0.05 px noise;
the largest error of the seven:

| Tilt | Circle | Largest error, mapped positions (µm) | image ellipse mapped (µm) | image circle scaled (µm) | stated u (µm) |
| --- | --- | ---: | ---: | ---: | ---: |
| 0° | 8 mm, 7 places | 2.67 | 2.62 | 7.5 | 2.15 |
| 0° | 30 mm, 7 places | 4.92 | 4.90 | 23.4 | 2.15 |
| 20° | 8 mm, 7 places | 4.46 | 4.40 | 69.0 | 2.22 |
| 20° | 30 mm, 7 places | 3.30 | 3.32 | 209.6 | 2.22 |
| 40° | 8 mm, 7 places | 4.92 | 5.14 | 617.8 | 2.48 |
| 40° | 30 mm, 7 places | 10.31 | 10.71 | 2270.1 | 2.48 |
| 41° diagonal | 8 mm, 7 places | 5.91 | 5.94 | 769.5 | 2.47 |
| 41° diagonal | 30 mm, 7 places | 4.43 | 4.29 | 2833.4 | 2.47 |

- Fitting on the plane and mapping an ellipse fitted in the image agree here.
  An outline that the lens bends visibly is no ellipse: then fit on the plane.
- A circle fitted in the image and multiplied by the local scale is wrong by
  up to 2.8 mm of 30 mm under 41° of tilt, and by 23 µm even without tilt.
- *Stated u* is for a pixel at the middle of the image. Pixels on the far side
  of a tilted plane are larger.

## Milestone 8: datasets, annotation, evaluation

`cargo run --release -p ov-cli --example m8_bench`, Windows 11, Intel Core
Ultra 7 356H, 31 GiB, 2026-12-12, at `5cb5191`. Through the dataset service,
without the desktop. *Median / 95th percentile* in milliseconds; one number
where the operation ran once. Other programs were open, and light work on the
same machine ran during the runs, so single values scatter (an earlier run
of the largest size took 164 s for the import).

### M8: many samples

Records with labels, metadata and boxes; the pictures are 8 × 6 pixels. This
measures records, **not a collection of real pictures**.

| Operation | 1 000 | 10 000 | 100 000 |
| --- | ---: | ---: | ---: |
| import with labels, metadata and boxes | 520.5 | 7330 | 100122 |
| freeze a version | 40.4 | 249.8 | 2246 |
| open the dataset and read it whole | 5.50 / 9.60 | 40.1 / 40.1 | 374.2 / 389.2 |
| the first hundred | 0.61 / 0.81 | 0.55 / 0.73 | 0.66 / 0.96 |
| a hundred somewhere in the middle | 0.58 / 0.72 | 0.42 / 0.54 | 0.69 / 0.93 |
| filter: partition, camera and label | 0.33 / 0.50 | 0.74 / 0.96 | 7.72 / 9.95 |
| sort by a number | 0.82 / 1.14 | 2.09 / 3.64 | 21.8 / 24.3 |
| count by camera | 0.75 / 1.11 | 1.41 / 2.16 | 15.6 / 18.4 |
| one sample with its annotations | 0.19 / 0.30 | 0.10 / 0.15 | 8.29 / 9.17 |
| change one label | 1.77 / 2.82 | 2.24 / 3.70 | 9.91 / 13.0 |
| draw a rectangle | 2.02 / 2.86 | 1.70 / 2.86 | 5.32 / 35.2 |
| undo | 1.87 / 2.39 | 1.65 / 2.06 | 4.12 / 23.5 |
| tag a tenth of them at once | 6.41 / 8.46 | 20.5 / 21.2 | 344.1 / 434.9 |
| freeze after these changes | 23.9 | 197.5 | 4923 |
| compare the two versions | 2.80 / 3.03 | 20.2 / 20.9 | 3371 / 3384 |
| check every annotation | 5.20 / 5.20 | 42.1 / 42.1 | 2154 / 2154 |
| find identical images | 0.99 / 0.99 | 9.84 / 9.84 | 1666 / 1666 |
| divide into three partitions (preview) | 4.32 / 4.32 | 35.3 / 35.3 | 2131 / 2131 |
| export as COCO without images | 20.1 | 184.5 | 3225 |
| study: compare, 30 metrics, intervals | 2178 | 5759 | 22445 |
| show the study: metrics, confusion matrix, curves | 0.80 / 1.18 | 0.86 / 1.27 | 0.58 / 0.66 |
| results: the wrong labels | 4.91 / 5.58 | 29.1 / 36.2 | 302.5 / 310.7 |
| one result with both annotations | 1.58 / 1.96 | 11.4 / 12.3 | 120.7 / 125.1 |
| every threshold on the score | 2.93 / 3.04 | 28.7 / 29.1 | 295.9 / 301.5 |
| **peak memory of the process** | 55 MiB | 411 MiB | 2154 MiB |
| on disk: `objects` | 2.0 MiB | 19.8 MiB | 197.8 MiB |
| on disk: `history` | 1.8 MiB | 14.9 MiB | 145.8 MiB |
| on disk: `cache` | 0.9 MiB | 9.3 MiB | 93.1 MiB |
| on disk: `studies` | 1.1 MiB | 10.0 MiB | 99.3 MiB |

- The import is dominated by writing one small file per picture.
- Opening means reading one row per sample; that and the memory grow with the
  number of samples (20 to 40 kB each while a study is evaluated). More than
  100 000 was not tried. Paging, filters and sorting stay below 40 ms.
- Comparing two versions reads both when many shards changed: here every
  tenth sample was tagged, so all of them.

### M8: pictures of a size

24 generated pictures of each size.

| Operation | 640 × 480 | 1920 × 1200 | 4096 × 3000 |
| --- | ---: | ---: | ---: |
| import 24 images | 358.4 | 149.2 | 177.6 |
| thumbnail, made | 2.78 / 3.55 | 5.30 / 6.35 | 18.3 / 19.4 |
| thumbnail, from the cache | 0.21 / 0.39 | 0.15 / 0.21 | 0.14 / 0.18 |
| proposals for one image, stored | 15.6 / 19.9 | 67.0 / 75.1 | 205.6 / 227.0 |
| assisted annotation: the area in a box | 1.81 / 2.38 | 13.0 / 14.3 | 66.0 / 70.0 |
| one stroke of the brush on an area | 6.15 / 11.4 | 10.4 / 32.2 | 18.3 / 21.9 |
| move a corner of a polygon with many points | 5.51 / 8.56 | 9.50 / 11.9 | 38.4 / 97.3 |
| what the editor draws over it | 4.54 / 5.44 | 11.6 / 13.2 | 26.5 / 27.5 |
| write the area as JSON | 0.001 / 0.002 | 0.002 / 0.003 | 0.006 / 0.008 |
| near duplicates: every image looked at | 45.2 | 92.5 | 324.6 |
| study of all images: run, compare, metrics | 1074 | 2092 | 5241 |
| the same under three rotations | 2887 | 6244 | 21525 |
| **peak memory of the process** | 198 MiB | 468 MiB | 1647 MiB |
| on disk: `objects` | 8.7 MiB | 56.6 MiB | 290.7 MiB |
| on disk: `history` | 7.4 MiB | 17.9 MiB | 44.4 MiB |
| on disk: `cache` | 0.6 MiB | 0.4 MiB | 0.4 MiB |
| on disk: `studies` | 6.3 MiB | 15.2 MiB | 37.6 MiB |

- The polygon has 132, 336 and 848 vertices.
- A study keeps as many pictures at once as it has workers (4), so its memory
  depends on their size. That it does not grow with their number was not
  measured separately.
- The time the desktop needs to paint was not measured: the built application
  runs in CI only.

## Milestone 8.5: training and trained models

Times, sizes and memory of training, export and inspection on the processor, for
four architectures and five whole inspections of the same board:
[examples/model-training](../examples/model-training/README.md#how-long-it-takes);
the numbers as measured are in `results/benchmark.json` there. No graphics card
was measured.

## Milestone 9: performance and execution

M8.5 (`969cf89`) against M9 (`e573354`), release builds with OpenCV and ONNX Runtime, in
turns on 2026-12-14: 7 rounds in processes of their own, 15 runs each after 3 to warm up,
median of the medians. Intel Core Ultra 7 356H, 16 threads, 31 GB, Windows 11, on mains,
nothing else running. Raw numbers: `examples/performance/results/`; how to repeat it:
[examples/performance](../examples/performance/README.md). Published values are equal in
all 22 without tolerance (`equal.mjs`). "No difference shown": some
rounds of one build were as fast as some of the other; everything else has p = 0.001
(Mann-Whitney, two-sided, over the rounds).

| Workload | M8.5, ms | M9, ms | M9 takes | First run of a process, ms |
| --- | ---: | ---: | ---: | ---: |
| industrial inspection 640x480 | 20.4 | 5.56 | 27 % | 49.5 → 39.7 |
| multiple components 640x480 | 8.66 | 4.00 | 46 % | 37.3 → 32.9 |
| industrial inspection 1920x1200 | 50.8 | 8.55 | 17 % | 77.6 → 43.4 |
| multiple components 1920x1200 | 25.7 | 8.92 | 35 % | 52.8 → 38.8 |
| industrial inspection 4096x3000 | 197 | 29.5 | 15 % | 225 → 64.4 |
| multiple components 4096x3000 | 77.9 | 24.3 | 31 % | 108 → 55.9 |
| 1000 components 4096x3000 | 303 | 59.7 | 20 % | 343 → 103 |
| precision measurement | 0.79 | 0.63 | 79 % | 30.2 → 30.3 |
| edge localization | 23.7 | 7.18 | 30 % | 50.9 → 38.1 |
| calibrated measurement | 21.0 | 10.1 | 48 % | 51.5 → 45.3 |
| raster overlays | 0.26 | 0.24 | no difference shown | 25.7 → 27.9 |
| nested functions | 0.02 | 0.03 | **130 %, slower** | 25.7 → 28.1 |
| PCB, classical | 281 | 49.7 | 18 % | 314 → 125 |
| PCB, fixed statistics | 202 | 43.8 | 22 % | 301 → 157 |
| PCB, hybrid with fixed statistics | 459 | 61.6 | 13 % | 506 → 186 |
| PCB, trained hybrid | 398 | 53.1 | 13 % | 1729 → 1525 |
| candle, trained anomaly model | 35.6 | 19.6 | 55 % | 190 → 179 |
| capsules | 102 | 62.2 | 61 % | 156 → 115 |
| surface of macaroni | 23.3 | 14.4 | 62 % | 58.6 → 48.4 |
| marking of a board | 326 | 33.9 | 10 % | 437 → 201 |
| 1000 additions in 10 chains | 0.33 | 0.46 | **137 %, slower** | 34.1 → 37.9 |
| 8 independent branches 4096x3000 | 128 | 30.8 | 24 % | 158 → 63.3 |

Two small workloads got slower: their tiny steps cost 0.01 and 0.12 ms more per
run, because dependencies, copies and reuse are kept account of. A new process that does little
starts 2 to 4 ms later. The times of one series were thrown away and taken again: something
else had used the computer, and the unchanged M8.5 was up to a fifth slower in it.

**What knowing files by content costs.** Until the last day of M9 a file counted as
unchanged when its size and times were the same, and a model replaced under the same ones
gave the old result. Now every file is read and compared: about 10 ms for 100 MB in memory
with several threads, three times that with one. The board inspection carries 376 MB of
learned statistics and pays the most: 42 → 53 ms, with one thread 166 → 271 ms; a model of
some megabytes pays nothing that shows; a preview of a 12-megapixel picture 1 to 2 ms more.

**Finding the pattern at any angle** was the largest cost in real pictures. A position is
given up as soon as even a perfect rest could not reach the score asked for; directions
are computed only where a hypothesis needs them, and the turned models are kept for the next
picture. The scores are the same to the last bit. What remains is divided among free threads.

**Where the time of one inspection goes** (board found, turned upright, judged by a
trained network):

| Stage | M8.5, ms | M9, ms |
| --- | ---: | ---: |
| reading the picture | 6.89 | 4.97 |
| localization | 369 | 27.4 |
| alignment | 1.60 | 1.41 |
| opening the model | 0.47 | 38.4 |
| preprocessing | 9.57 | 2.43 |
| inference | 13.0 | 12.2 |
| postprocessing and region analysis | 3.53 | 1.57 |
| the engine itself | 0.06 | 0.33 |
| **whole** | 406 | 55.3 |
| whole, with full diagnostics | 406 | 56.7 |
| whole, held to one thread | cannot be asked for | 279 |

**More threads** (all reports equal to that with one):

| Workload | 1 thread, ms | 4, ms | 16, ms | 16 against 1 | Memory, 1 → 16 | Stops after its limit (1 / 16 threads) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| industrial inspection 4096x3000 | 47.0 | 31.1 | 29.6 | ×1.59 | 51 → 54 MB | 29 / 14 ms |
| multiple components 4096x3000 | 48.1 | 27.2 | 23.5 | ×2.05 | 131 → 140 MB | 1 / 1 ms |
| 1000 components 4096x3000 | 198 | 85.0 | 72.3 | ×2.73 | 144 → 155 MB | 33 / 1 ms |
| nested functions | 0.03 | 0.03 | 0.03 | ×1.02 | 36 → 36 MB | too short to stop |
| PCB, trained hybrid | 271 | 91.2 | 61.1 | ×4.43 | 784 → 785 MB | 1438 / 1253 ms |
| capsules | 82.4 | 63.0 | 60.2 | ×1.37 | 54 → 68 MB | 18 / 13 ms |
| 8 independent branches 4096x3000 | 137 | 41.4 | 31.0 | ×4.44 | 43 → 43 MB | 5 / 1 ms |

So threads bring 1.4 to 4.4 times here, and the rest of the gain in the next table comes from
doing less. What was asked to stop while it opened a model answers only when the model is
open, over a second later: ONNX Runtime cannot be interrupted there. Until this measurement
`--threads 1` had not held for parallel parts inside a step; now it does.

**Memory**, the highest working set:

| Workload | M8.5, MB | M9, MB |
| --- | ---: | ---: |
| industrial inspection 640x480 | 26 | 27 |
| multiple components 640x480 | 25 | 30 |
| industrial inspection 1920x1200 | 33 | 31 |
| multiple components 1920x1200 | 46 | 50 |
| industrial inspection 4096x3000 | 61 | 53 |
| multiple components 4096x3000 | 143 | 138 |
| 1000 components 4096x3000 | 192 | 155 |
| precision measurement | 21 | 23 |
| edge localization | 21 | 23 |
| calibrated measurement | 26 | 27 |
| raster overlays | 27 | 28 |
| nested functions | 37 | 39 |
| PCB, classical | 58 | 64 |
| PCB, fixed statistics | 185 | 144 |
| PCB, hybrid with fixed statistics | 198 | 157 |
| PCB, trained hybrid | 783 | 786 |
| candle, trained anomaly model | 178 | 177 |
| capsules | 59 | 69 |
| surface of macaroni | 35 | 35 |
| marking of a board | 95 | 100 |
| 1000 additions in 10 chains | 245 | 246 |
| 8 independent branches 4096x3000 | 42 | 43 |

**Again with one change** (`incremental.json`) and **previews** (`previews.json`): in
[performance.md](performance.md) and the [report](m9-report.md). **The window**:
[interaction-performance.md](interaction-performance.md).
