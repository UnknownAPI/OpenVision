# OpenCV node generation

How OpenCV operations become OpenVision nodes, and how coverage is tracked.
Decision: [ADR 0037](adr/0037-opencv-node-generation.md). Image exchange:
[image-interoperability.md](image-interoperability.md). Current coverage:
[opencv-coverage.md](opencv-coverage.md) (generated).

## Files

| File | Written by | Content |
| --- | --- | --- |
| `crates/ov-opencv/inventory/opencv-<version>.json` | `cargo run -p ov-opencv --example inventory -- <bindings dir> <file>` | what the `opencv` crate bound: functions by C++ name with their overloads and default-argument variants, classes with their methods, per module |
| `crates/ov-opencv/nodes.json` | people | specifications of generated nodes |
| `crates/ov-opencv/coverage.json` | people | custom adapters, excluded and planned operations, each with a reason; the modules of the build |
| `crates/ov-opencv/src/generated.rs` | generator | `NODE_TYPES`, enum types, node definitions, adapters, registration |
| `crates/ov-opencv/tests/generated_nodes/cases.rs` | generator | behaviour tests of every generated node |
| `crates/ov-opencv/coverage-report.json` | generator | every inventoried function with its status (machine-readable) |
| `docs/opencv-coverage.md` | generator | the same, summarised for people |

Regenerate after changing `nodes.json`, `coverage.json` or the inventory:

```sh
OV_UPDATE_GENERATED=1 cargo test -p ov-opencv --test generation
```

Without the variable the same test fails when a generated file differs from
what the generator makes of the inputs, so CI catches hand edits and stale
files (it runs in the core-only jobs: generation needs no OpenCV). The
inventory is regenerated when the OpenCV or `opencv` crate version changes
(it needs a build with OpenCV, whose binding sources are in
`target/<profile>/build/opencv-<hash>/out/opencv`).

## A node specification

```json
{
  "id": "opencv.imgproc.gaussian_blur",       // opencv.<module>.<name>
  "name": "Gaussian Blur",
  "description": "…",                          // what it does, for people and agents
  "category": "OpenCV/Filtering",
  "module": "imgproc", "operation": "GaussianBlur",   // must be in the inventory
  "binding": "gaussian_blur",                  // a Rust function bound for it
  "formats": ["gray8", "gray16", "gray32f", "rgb8", "rgba8"],
  "output_format": "same",                     // or a fixed format, e.g. "gray32f"
  "params": [
    { "id": "kernel_size", "name": "Kernel Size", "type": "int", "default": 5,
      "min": 1, "max": 255, "odd": true, "description": "…" },
    { "id": "border", "name": "Border", "type": "enum", "enum": "opencv.border",
      "default": "reflect_101", "advanced": true, "description": "…" }
  ],
  "validate": [ { "when": "{a} > {b}", "code": "…", "message": "…" } ],
  "prelude": [ "let kernel = …;" ],            // Rust lines before the call
  "call": "imgproc::gaussian_blur(src, &mut dst, core::Size::new({kernel_size}, {kernel_size}), …)",
  "pointwise": false,                          // true: padded rows may be lent as a view
  "uniform": { "in": 100, "out": 100 },        // behaviour check: a uniform image maps to this value
  "returns": { "id": "threshold", "name": "Threshold", "description": "…" }
                                               // optional: the call's f64 result as a Float output
}
```

Parameter types: `int`, `float`, `bool`, `enum` (one of the `enums` of the
file, registered as types `opencv.<name>`). `min`/`max` become the input's
`range` (checked before running for constants, by the adapter for
connected values: `value-out-of-range`), `odd` a check with
`invalid-kernel-size`, `advanced` the input's advanced flag. In `call`,
`prelude` and `validate`, `{param}` is the checked value of a parameter;
`src` is the lent input, `input` the OpenVision image and `dst` the output
matrix. Only `{lower_case_identifier}` is a placeholder; other braces are
Rust code. Several nodes may share one operation (a fixed and an automatic
threshold); the coverage report lists them all.

## Further mechanisms

| Field | Effect | Used by |
| --- | --- | --- |
| `second_input` | a second image port (`src2` in the call), lent like the first; both must have the same format, size and placement in one frame (`require_aligned`: `format-mismatch`, `size-mismatch`, `frame-mismatch`); nothing is converted or resampled | arithmetic, bitwise |
| `geometry` | an `Affine2` expression from output pixel coordinates to input ones (`w`, `h`, `ow`, `oh` are the sizes); the result keeps the input's frame and source and is placed by `ImageSpatial::resampled`, so overlays and measurements line up with the original | flip, rotate, pyramids, resize, rotation about the centre |
| `results` | Float, Int or Bool outputs computed from locals after the call (`returned` is the call's own result) | Otsu's level, statistics |
| `image_output: false` | the node only measures | Count Non-Zero, Mean, Minimum and Maximum |
| `limits` | what of the operation the node leaves out; the report lists the operation as "generated, partial" with it | 3 × 3 convolution, colour conversions, statistics |

Generated tests follow the mechanisms: two-image nodes are run with a
second image and refuse a second image of another size, frame, placement
or format; geometric nodes must put an off-centre bright square back where
it was in the frame (within a pixel; replacing a flip's mapping by the
identity fails it); measuring nodes report the expected values on a
uniform image.

## Statuses in coverage.json

`supported`, `custom adapter`, `partial`, `awaiting type` (needs a value
type or generator template OpenVision does not have yet: complex spectra,
matrices, variable outputs), `planned` (scheduled in a named increment),
`platform-specific`, `unavailable`, `excluded`. Every status but
`supported` needs a reason; unknown statuses are refused. Modules that are
in the OpenCV build but not bound by the `opencv` crate are listed in the
report as awaiting binding.

## What the generator refuses

The generator checks a specification before generating anything
(`codegen::check`, tested by `unchecked_specifications_are_refused`):
the operation and the binding exist in the inventory and the call calls
that binding; identifiers are lower case and in the `opencv.<module>.`
namespace; every format exists; every parameter's default is of its type,
inside its range, odd when it must be, a variant of its enum; every
`{param}` names a parameter. Nothing is generated because a signature
parses: only operations someone specified, with the formats and parameter
ranges OpenCV documents for them.

## What a generated node does

1. Requires one of the accepted formats (`unsupported-pixel-format`).
2. Reads and checks every parameter, then the `validate` rules.
3. Lends the input (`lend`, or `lend_pointwise` for pointwise operations),
   runs the prelude and the call, copies the result into a new image of the
   output format (an exact type check, no conversion).
4. Keeps the input's frame, origin and source (pixel-preserving).

OpenCV errors become `opencv-error`. Generated tests run every node in
every accepted format on images with padded rows and check: size, format,
frame and source of the result, the input unchanged byte for byte, the
uniform-image behaviour, a parameter out of range refused, a format outside
the list refused.

## Custom adapters and overrides

An operation that does not fit the template (several outputs, geometry
results, stateful algorithms, native resources) gets a custom adapter in
`src/native.rs` or a module of its own, using the same helpers
(`interop`, `adapter`), and an entry in `coverage.json` with status
`supported` and strategy `custom adapter` (Canny is one: it keeps a
hand-written adapter as the reference). A specification may also override
parts of the template: `prelude` for setup (structuring elements),
`validate` for parameter combinations OpenCV refuses (Sobel orders), a
fixed `output_format`. The generated `NODE_TYPES` lists both kinds, so the
capability declares every node a build without OpenCV lacks.

### Operations that keep state

`src/stateful.rs` is the template for an OpenCV object that lives from one
run to the next (a background model, a tracker): `keeps(step)` makes the
factory, `KEEPS_STATE` the capabilities, and the step gets its own
`Option<S>`. Its rules are at the top of the file: check the inputs before
touching the state, take the state out while OpenCV works on it, start again
when what it was made for changes, and say in an output how much it has seen.
`opencv.video.background` (MOG2) is the first. The engine does the rest for
every stateful node: no result from a cache, loops around it in turn, no
recomputation behind a person's back, and a new instance after a panic.

## Statuses

`generated` (from `nodes.json`), `supported` / `custom adapter` / `partial`
(hand-written), `planned`, `platform-specific`, `unavailable`, `excluded`
(with a reason), and `not assessed` for the rest of the inventory.
Operations are counted by C++ name; overloads and default-argument variants
are listed but not counted separately, so statistics are not inflated.
