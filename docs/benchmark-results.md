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
