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
