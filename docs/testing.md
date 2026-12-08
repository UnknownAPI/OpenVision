# Testing

Two different things are called "testing" here: tests *of OpenVision* and
tests *of workflows written by users*. (Neither is a spatial fixture — that
is a coordinate-system concept.)

## Testing workflows — implemented

A suite file sits next to the workflow:

```json
{
  "format": "openvision.test",
  "format_version": 1,
  "workflow": "foreground_ratio.ovflow.json",
  "cases": [
    {
      "name": "accepts the sample",
      "inputs": { "image_path": "sample.ppm", "max_ratio": 0.8 },
      "status": "completed",
      "expect": {
        "foreground_pixels": { "equals": 12 },
        "ratio": { "approx": { "value": 0.75, "tolerance": 1e-12 } },
        "pass": { "equals": true }
      }
    }
  ]
}
```

- `inputs`: literals for workflow inputs, adapted to the declared types.
- `status`: expected run status (`completed` by default, or `failed`,
  `cancelled`).
- `expect`, per published output:
  - `{"equals": literal}` — valid and exactly equal;
  - `{"approx": {"value", "tolerance"}}` — valid number within tolerance;
  - `"invalid"` — the output is invalid (its source failed or did not run).

Run with `ov test <suite> [--json]`. Exit code 0 if all cases pass, 1 if any
fail, 2 if the suite or workflow cannot be loaded or compiled. The executor is
reset between cases. The library entry point is `ov_engine::run_suite`.

## Testing OpenVision — implemented

| Layer | Where | What |
| --- | --- | --- |
| Contracts | unit tests in `ov-core` | ids, images, values, registry atomicity |
| Nodes | unit tests in `ov-std` and the example extension | each node in isolation via `ExecContext::new` |
| Engine | `crates/ov-engine/tests/engine.rs` | compile diagnostics, ordering, execution, failure propagation, state, custom types — using a test-defined extension and public APIs only |
| End to end | `crates/ov-cli/tests/cli.rs` | the `ov` binary against `examples/foreground-ratio` |

## Planned

Image and geometry assertions, golden references, dataset-driven validation
with classification statistics (confusion matrix, false accept/reject rates),
measurement statistics (repeatability, reproducibility), fault injection,
simulated devices, performance regression thresholds, exportable reports.
