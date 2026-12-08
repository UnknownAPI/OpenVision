# Dimensional inspection

Judges repeated measurements of one dimension against a tolerance. The
workflow needs no image; it demonstrates the programming model.

```sh
cargo run -p ov-cli -- run  examples/dimensional-inspection/dimensional_inspection.ovflow.json
cargo run -p ov-cli -- test examples/dimensional-inspection/dimensional_inspection.ovtest.json
cargo run -p ov-cli -- run  examples/dimensional-inspection/dimensional_inspection.ovflow.json \
    -i "measurements=[10.0, 10.5, 9.75, 9.75]" --set mode=mean --set guard_band=0.05
```

## What it uses

| Feature | Where |
| --- | --- |
| List input | `measurements: List<Float>` |
| Structure constant | variable `spec` of type `example.tolerance` (`nominal`, `minus`, `plus`) |
| Enum | configuration variable `mode` of type `example.inspection_mode` (`every`, `mean`) |
| Configuration variable | `guard_band`, overridden per run with `--set` or "Run with" in the editor |
| Execution variable with an expression | `limits = example.limits(spec, guard_band)` |
| Extension types | the two structures, the enum and the opaque `example.limits` come from `examples/extensions/ov-ext-example` |
| Extension functions | `example.limits`, `example.within`, `example.deviation` |
| Generic collection nodes | `std.list.length`, `std.list.min`, `std.list.max`, `std.optional.require` (the element type is inferred from the input) |
| Generated structure node | `example.dimension_report.make` |
| Expressions | on the ports of `report`, `pass` and `reason` |

## Outputs

| Output | Type | Meaning |
| --- | --- | --- |
| `pass` | Boolean | whether the part is accepted |
| `reason` | String | why |
| `report` | `example.dimension_report` | count, mean, smallest, largest, worst deviation |
| `limits` | `example.limits` | the acceptance interval that was applied (opaque; shows `lower`, `upper`, `width`) |

## Rejected is not invalid

A measurement outside the limits gives `pass = false` in a completed run:
the part is rejected. Two situations make the inspection itself fail, so
that every output is *invalid* and no verdict exists:

- no measurements: `std.optional.require` fails on the absent minimum, and
  `mean` of an empty list is an error;
- a guard band wider than the tolerance: `example.limits` refuses to produce
  an empty interval.

The test suite has two cases of each kind: accepted, rejected and invalid.
