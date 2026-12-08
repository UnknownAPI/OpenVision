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

Notes for meaningful numbers:

- Use a `--release` build.
- `std.image.load` includes file-system time; its spread is mostly the OS.
- Timer resolution on Windows is about 100 ns; sub-microsecond nodes are at
  the noise floor.

## Planned

Throughput and jitter, memory / allocation / copy tracking, queue-wait and
acquisition / communication breakdown, execution timelines, stored baselines
with regression thresholds, dataset-driven benchmarks, access from the
desktop application.
