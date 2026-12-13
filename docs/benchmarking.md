# Benchmarking

## Implemented

Every `ExecutionReport` contains, per node, the time spent inside the node's
`execute` and the wall time of the whole run, measured with
`std::time::Instant` (monotonic). Run total minus the sum of node times is
reported as **engine overhead** (input gathering, conversions, bookkeeping).

```
ov bench <workflow> [-i id=value]… [--iterations N] [--warmup W] [--json]
```

executes the workflow `W + N` times with one executor and reports, for each
node, for the overhead and for the total: min, mean, median, p95, p99, max.
Percentiles use the nearest-rank method. Defaults: 100 iterations, 10 warm-up
runs. A run that does not complete aborts the benchmark (exit code 1) — a
failing workflow is not measured.

Library entry point: `ov_engine::run_benchmark`.

`ov bench` takes the options of `ov run`, including `--trace`, so the cost
of a trace level can be measured on any workflow.

`cargo run --release -p ov-cli --example m3_bench` measures what `ov bench`
cannot express as a workflow file: the cost of a call, a branch and an
iteration by comparison, validation, projections and patches
([results](benchmark-results.md)).
`cargo run --release -p ov-cli --example m4_bench` measures the spatial
nodes (rasterization, localization, transforms, placing regions) on
generated images, and the fixtured-inspection example.

Notes for meaningful numbers:

- Use a `--release` build.
- `std.image.load` includes file-system time; its spread is mostly the OS.
- Timer resolution on Windows is about 100 ns; sub-microsecond nodes are at
  the noise floor.

`cargo run --release -p ov-cli --example m7_bench` measures calibration,
physical measurement and rectification at three image sizes, and compares
mapping positions with rectifying the image.

`cargo run --release -p ov-cli --example m8_bench -- samples 10000` measures a
dataset of so many small records, `-- images 1920x1200` annotation and
evaluation on pictures of a size ([results](benchmark-results.md)).

## Planned

Throughput and jitter, memory / allocation / copy tracking, queue-wait and
acquisition / communication breakdown, execution timelines, stored baselines
with regression thresholds, dataset-driven benchmarks, access from the
desktop application.
