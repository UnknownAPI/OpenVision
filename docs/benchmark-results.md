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
