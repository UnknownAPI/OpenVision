# Extension SDK

The SDK is the `ov-core` crate. **Implemented:** statically linked Rust
extensions. Other modes are planned; see [architecture.md](architecture.md).

SDK version: `ov_core::SDK_VERSION` (currently 0.16.0; 0.16 added inputs that name a file (`InputDefinition::naming_file`); 0.15 added reduced previews (`Registrar::register_reduced_preview`, `ov_core::preview`), ADR 0079, what a difference between two resources means (`ResourceCodec::compare`), search strategies (`Registrar::register_search_strategy`, `ov_core::search`), ADR 0077, one budget of threads (`ov_core::threads`), ADR 0074, what a value contains and holds (`ov_core::identity`, `CustomValue::{content_key, memory}`, `ov_core::memory`), ADR 0075 and 0076, files a result depends on (`ExecContext::depends_on`) so that it can be used again, work kept between runs (`ov_core::memo::Memo`), and image views (`Image::{view, part, contiguous}`: a row may be followed by bytes of another image, so use `stride`); 0.14 added training backends (`Registrar::register_training_backend`, `ov_core::training`), ADR 0070, and ways to choose samples (`Registrar::register_sample_selector`, `ov_core::selection`), ADR 0072, see [training-worker.md](training-worker.md); 0.13 added contributions to datasets and evaluation (`Registrar::register_data`, `ov_core::data`), see [Datasets and evaluation](#datasets-and-evaluation), and, for overlays of types that are annotated, `OverlayDefinition::{with_mapping, with_removal, with_area, with_painting}` with `Mask` and `ShapeMap`; 0.12 added mappings between plane frames (`ov_core::PlaneMapping`, `MappingValue`, `MatrixMapping`, `Conic`) and resampling through them (`RemapTable`, `RemapGrid`, `RemapCache`), ADR 0063, docs/mappings.md, and `ExecContext::structure`, which builds a structure of another extension from some of its fields and the declared defaults of the others; 0.11 added source presets (`SourcePreset`, `ResourceSourceDescription::presets` — a description built literally needs `presets: Vec::new()`), starter workflows (`ResourceSource::starter`, `StarterRequest`) and shared resampling (`ov_core::imaging`), ADR 0058; 0.10 added resource sources (`ResourceFormatDefinition::with_source`, `ResourceSource`, `SourceRequest`), summary tables (`ResourceSummary::tables`, `SummaryTable`) and pinned loader inputs (`with_pinned_input`), ADR 0057 — a `ResourceSummary` built literally needs `tables: Vec::new()`; 0.9 added device policies (`ov_core::inference::{DevicePolicy, choose_device}`) and the remote inference contract (`ov_core::inference::remote`), ADR 0055; 0.8 added `ModelSchema::external_files` and `ov_core::checksum` (SHA-256), ADR 0049; 0.7 added inference backends: `register_inference_backend`, `ov_core::inference`, `ExecContext::inference_backends`, ADR 0047; 0.6 added tensors: `Value::Tensor`, `core.tensor`, `ov_core::tensor` with host and device storage, ADR 0046 — an exhaustive `match` on `Value` needs a new arm; 0.5 added resource formats, `register_resource_format` and `TypeDefinition::resource`; 0.4 added `declare_capability` and the `missing` part of `Diagnostic`; 0.3 added quantity types, `register_quantity_nodes` and `register_invariant`). Before 1.0 a minor
version change is breaking; the registry refuses extensions built for an
incompatible SDK.

## A complete extension

```rust
use ov_core::{
    core_types, stateless, ExecContext, Extension, ExtensionId, ExtensionManifest, Image,
    InputDefinition, NodeDefinition, NodeError, NodeTypeId, OutputDefinition, PortId,
    Registrar, RegistryError, Version, SDK_VERSION,
};

pub struct MyExtension;

impl Extension for MyExtension {
    fn manifest(&self) -> ExtensionManifest {
        ExtensionManifest {
            id: ExtensionId::from_static("acme.imaging"),
            name: "Acme Imaging".into(),
            version: Version::new(1, 0, 0),
            sdk_version: SDK_VERSION,
            license: "Apache-2.0".into(),
            description: "Acme's image tools.".into(),
        }
    }

    fn register(&self, registrar: &mut Registrar) -> Result<(), RegistryError> {
        registrar.register_node(
            NodeDefinition::new(NodeTypeId::from_static("acme.image.passthrough"), "Passthrough")
                .with_category("Image/Acme")
                .with_input(InputDefinition::new(
                    PortId::from_static("image"), "Image", core_types::IMAGE))
                .with_output(OutputDefinition::new(
                    PortId::from_static("image"), "Image", core_types::IMAGE)),
            stateless(|ctx: &mut ExecContext<'_>| -> Result<(), NodeError> {
                let image: Image = ctx.input("image")?;
                ctx.set_output("image", image)
            }),
        );
        Ok(())
    }
}
```

The host loads it with `registry.load(&MyExtension)`. Loading is atomic: if
anything is invalid (duplicate id, unknown port type, default of the wrong
type, incompatible SDK) nothing is registered.

A working example lives in `examples/extensions/ov-ext-example`; the standard
library `crates/ov-std` is a larger one.

## What can be registered

| Item | API | Status |
| --- | --- | --- |
| Data types: enums, structures, quantities, opaque types | `register_type` | implemented |
| Invariants of structure types | `register_invariant` | implemented |
| Generated nodes for structures and quantities | `register_struct_nodes`, `register_quantity_nodes` | implemented |
| Conversions (implicit or explicit) | `register_conversion` | implemented |
| Nodes | `register_node` | implemented |
| Functions for expressions | `register_function` | implemented |
| Overlays and edit handles of a type | `register_overlay` | implemented |
| Diagnostic plots of a type (profiles, residuals, spectra) | `register_plot` | implemented; ADR 0043 |
| Compact lists of structures (outlines, point sets) | `Value::packed_list`, `PackedStructs`, `ListValue::packed` | implemented; ADR 0039 |
| Diagnostic outputs, skipped below the run's level | `OutputDefinition::diagnostic`, `ExecContext::diagnostics` | implemented; ADR 0045 |
| Agent tools (pure JSON in, JSON out, for AI agents) | `register_agent_tool` | implemented; [agent-tools.md](agent-tools.md) |
| Optional capabilities (a native library, a backend, hardware), available or not, with their node types | `declare_capability` | implemented; see below |
| Parts of datasets and evaluation: metadata fields, checks, analyses, metrics, transformations, study analyses, reports, formats, storage | `register_data` | implemented; see [Datasets and evaluation](#datasets-and-evaluation) |
| What explains something: guides, notes on parameters, mistakes, alternatives, figures, codes, demonstrations, examples, tutorials, paths, comparisons | `register_learning` | implemented; [learning.md](learning.md), ADR 0085 |
| Devices, protocols, compiler passes, UI contributions, … | — | planned |

Manifests carry id, name, version, SDK version, licence and description.
An extension that builds on another one's types (a conversion to
`std.region`, a field of type `std.point2d`) names it in
`Extension::requires`; loading it before that extension fails with
`RegistryError::MissingExtension` instead of with an unknown type somewhere
in its registration. `ExampleSpatialExtension` (`example.spatial`, in the
example crate) requires `openvision.std` and adds a ring-shaped region type,
`example.annulus`, with an implicit conversion to `std.region`. Versions of
required extensions and declared permissions are planned; nothing would
enforce them yet.

### Packed lists

Long lists of one structure type — a polygon's vertices, a point set —
can be built as `Value::packed_list(PackedStructs::new(element, layout,
numbers))`: the number fields as rows of one array, fields equal for every
item (a point's frame) once, the layout in the structure's field order. It
is the same value as the list of its items: `items()` builds them on first
use, `len()` and `packed()` never do, so a reader that only needs the
numbers takes them from `packed()`. The example extension builds its
annulus polygons this way (`annulus.rs`).

### Diagnostic plots

`register_plot(PlotDefinition::new(ty, draw))` gives values of a type the
extension registers a chart (ADR 0043): `draw` returns a `Plot` — axes
with labels and units, series (`y` may have gaps), markers with a state
(`candidate`, `accepted`, `rejected` with a `detail`, `expected`),
levels, and optionally `along`, where the x axis lies in an image. Plain
numbers: frontends choose the drawing. A plot is computed only when a
frontend asks for it, bounded to 4000 points per series for display, and
contained against panics. Values of the type inside lists, optionals and
structures get plots too. The example extension plots its dimension
report (`examples/extensions/ov-ext-example/src/dimensions.rs`).

### Overlays

`register_overlay(OverlayDefinition::new(ty, draw))` tells frontends how a
value of a type the extension registers is drawn over an image: `draw`
returns an `Overlay` — a frame and primitives (`Shape::Point`, `Polyline`,
`Circle`, `Line`, `Axes`, `Label`) in that frame's coordinates — and
optionally `Handle`s. `.with_handles(move)` makes values editable: `move`
returns the value with a handle moved to (x, y); the registry checks the
result against the type's invariants. Both are pure, contained against
panics, and never touch pixels. `example.annulus` in the example crate
draws both circles and has `center`, `inner` and `outer` handles
([ADR 0025](adr/0025-overlays-and-handles.md)).

`.with_role(role)` after `.with_handle(..)` says what dragging that handle
does (`HandleRole`): `Move` (the whole value), `Resize` (the size about the
`Move` handle), `Rotate` (about the `Move` handle), `Vertex` (one vertex of
several) or `Insert` (a new vertex where it is dropped). Frontends derive
their constraints from it, the same for every type: with Shift a `Move` or
`Vertex` handle stays on one axis, a `Resize` handle on the line from the
`Move` handle (proportions kept) and a `Rotate` handle turns in 15° steps.
The constraint only changes the point passed to `move`; a handle without a
role is never constrained. The example annulus gives its handles roles; the
standard polygon draws an `Insert` handle in the middle of every edge, and
dragging it inserts a vertex there.

`.with_creation(gesture, create)` lets a person draw new values over an
image: `gesture` is `Gesture::Click` (one point), `Gesture::Drag` (where a
drag began and ended) or `Gesture::Clicks { min, max }` (points clicked one
by one); `create(frame, points)` returns the value in that frame. The
registry refuses points that do not complete the gesture or are not finite
before calling it, contains a panic, and checks the type's invariants on
the result (`Registry::create_value`). The catalog lists the gesture as the
type's `creation`, so frontends offer a draw tool without knowing the type.
`example.annulus` is dragged from its centre out to its outer circle
([ADR 0030](adr/0030-geometry-creation.md)).

`register_overlay(OverlayDefinition::composite(ty, parts))` draws a value
as *other* values: `parts` returns the values to draw (any type with an
overlay, the extension's own or another's) and an `OverlayStyle` (colour,
label). The registry draws the parts through their own overlays and
applies the style over theirs; composites have no handles. This is how a
type contributes its own visualisation without frontend code:
`example.ring_check` (an annulus and a pass flag) is drawn as its ring in
green or red with "pass"/"fail" (`examples/extensions/ov-ext-example/src/check.rs`,
[ADR 0028](adr/0028-workflow-drawings.md)). The standard library's
`std.drawing` (nodes `std.draw`, `std.draw.merge`) is built the same way.

`.with_placement(place)` declares the type's values poses: `place` returns a
`Placement` — a similarity (offset, angle in radians, positive scale) from
frame `from` to frame `to`, and the acquisition `source` when it was found
in an image. Editors then draw and edit values of `from` over images of
`to` through it; the value itself never changes frame. `example.shift` in
the example crate is a translation with a placement.

### Reduced previews

While a person drags a setting, a node can be shown on a smaller picture if its
author says how its settings change with the size. Lengths shrink with the
picture, areas with its square:

```rust
r.register_reduced_preview(
    NodeTypeId::from_static("example.image.invert"),
    Arc::new(ScaledInputs::default()), // no setting depends on the size
);
// A smoothing: ScaledInputs { lengths: vec![kernel_size], ..Default::default() }
```

A node that is not a plain function of lengths and areas implements
`ov_core::preview::ReducedPreview` itself, or has none: then an approximate
preview is refused rather than guessed. Only the extension that registered a
node can do this for it. Never register one for a measurement.

## Optional capabilities

An extension whose nodes depend on something a build or a machine may lack
declares it, in every build, with `Registrar::declare_capability`:

```rust
let capability = if have_backend {
    ExtensionCapability::available("opencv", "OpenCV", "OpenCV 4.14.0")
} else {
    ExtensionCapability::unavailable("opencv", "OpenCV", "built without OpenCV; …")
};
registrar.declare_capability(capability.with_node_types(node_types));
```

An available capability lists node types the extension registers; an
unavailable one lists node types it would bring, which nobody may register.
The registry checks both (`RegistryError::InvalidCapability`). Capabilities
are in the catalog (`Catalog::capabilities`, `ov nodes`, MCP
`search_catalog` with kind `capabilities`), and a workflow that uses one of
those node types here is reported with `capability-unavailable` and the
reason, and kept intact ([ADR 0035](adr/0035-unavailable-extensions-and-capabilities.md)).
`openvision.opencv` declares `opencv`; the example extension declares an
`example-accelerator` it never has, as the SDK proof.

## Images

An `Image` is immutable and shared; a node reads its input and allocates a
new image for its output. Its `PixelFormat` is one of `gray8`, `rgb8`,
`rgba8`, `gray16`, `gray32s` (label maps, integer results) and `gray32f`
(scalar fields); `gray16` and `gray32s` arrived in SDK 0.4 with M6, so an
extension that matches on `PixelFormat` exhaustively must handle them. Take
the formats a node means and refuse the others with a stable code; never
convert implicitly. `PixelFormat::is_8bit`, `channels` and
`Image::scalar_at` help. Meanings, conversions and the OpenCV boundary:
[image-interoperability.md](image-interoperability.md).

## Node contract

- A `NodeDefinition` is static metadata: id, version, display name,
  description, category, inputs (with optional literal defaults), outputs,
  `Capabilities`.
- A `NodeFactory` creates one `Node` per instance in a workflow. Use
  `stateless(fn)` for pure functions; implement `Node` yourself to keep state
  (and implement `reset`).
- In `execute`, read inputs with `ctx.input::<T>("port")` (built-in kinds) or
  `ctx.input_value("port")` + `downcast_ref::<T>()` (custom types), and set
  **every** declared output with `ctx.set_output`. The engine fails the node
  if an output is missing, undeclared or of the wrong type.
- Return `NodeError` with the fitting kind: `invalid_input`, `io`,
  `processing`, `cancelled`, `internal`. (`budget` is raised by the engine
  when a run exceeds its limits; `NodeError::path` is filled in by the engine
  when the node ran inside a subgraph.)
- Never mutate inputs. Images are immutable; produce a new one. If every
  output pixel stays where its input pixel was (a filter, a threshold),
  finish with `.derived_from(&input)` so the result keeps the input's frame,
  origin and source; for a crop, also move the origin with `with_spatial`.
  An image built without it is a new acquisition in frame `image`, which
  fixtures found in the input refuse (see
  [ADR 0023](adr/0023-fixtures-and-image-metadata.md); `example.image.invert`
  keeps the metadata, `example.image.flip`, which moves pixels, does not).
- Give a failure a stable code with `NodeError::with_code` when callers or
  tests should tell it apart (listed in
  [execution-model.md](execution-model.md#node-error-codes)).
- Resolve relative file paths with `ctx.resolve_path`.
- Declare capabilities truthfully. A node that reads a file or device is not
  `deterministic`; one that writes anything has `side_effects`.
- A node with an effect acts on a **resource** the host provides for the
  run: ask for it with `ctx.resource::<T>()` (an `Arc<T>`; a missing one is
  an `io` failure) instead of opening things named in the workflow. Tests
  pass `ExecContext::with_resources`. Only a node that declares `side_effects` reaches
  resources: for any other the engine refuses with an `internal` error, so
  a node whose author left the declaration out cannot act where the engine,
  effect ordering and automatic recomputation expect no effect.
- Implement `Node::end_run` to release what the node acquired for a run. It
  is called once after every run in which the node executed, however the
  run ended. `example.journal.append` (`src/journal.rs` of the example
  extension) shows both; see
  [state-and-effects.md](state-and-effects.md#resources).

### Advanced settings and ranges

`InputDefinition::advanced()` marks a setting most uses leave at its default;
editors fold it away. `with_range(min, max)` declares the values a number
input accepts (either bound may be `None`): a constant outside it is an error
of the workflow (`value-out-of-range`), found before running; a connected
value is the node's to check, with the same code. Both are in the catalog,
so editors and agents see them. `example.contrast_map` (input `reach`) uses
both. Since SDK 0.4.

`applies_when(input, values)` says that a setting matters only while another
input of the node has one of some constant values: RANSAC's seed while the
method is RANSAC (`std` fit tools), the contrast map's `ceiling` while `limit`
is on (`example.contrast_map`). Editors leave it out until then, show it
whenever it is set or wrong, count what they left out and find it in a
search. It changes nothing in a run: the input keeps its value. Registration
refuses a condition on an input the node does not have, on the input itself,
with no values or with values the other input cannot hold.

### Inputs that name a file

`InputDefinition::naming_file(&[".png", ".bmp"])` says that a text input names
a file and what its name ends with. Editors then offer the files of the
project, take one that is dropped on the property, and show a file dropped on
the graph as the node that reads it. It restricts nothing: the node says when
it runs what it can read. The input that a resource format names in
`with_loader` needs no such word, and is better: the service checks the file
before it is used and fixes its version. `std.image.load` and
`example.tolerance.load` use it. Since SDK 0.16.

### Descriptions

Give every node, type, enum variant, structure field, type parameter and
function a description that says what it does, not what it is called. The
catalog is what people see in the editor and what automated agents read to
decide which node to use. For the extensions the applications load, a test
(`everything_in_the_catalog_is_described`) fails if one is missing. Port
descriptions are optional for now.

### Panics

Return errors; do not panic. If `execute` or an expression function panics
anyway, the engine reports a failed node (`internal`, "the node panicked: …")
and discards the node instance, so a stateful node starts again from its
initial state. This is a safety net for bugs, not an error channel: the
message is whatever the panic carried. A panic in `end_run` is caught as
well and reported as `cleanup-failed`. Panics in `register`, the node
factory, `reset` or `CustomValue` methods are not caught
([ADR 0017](adr/0017-panic-containment.md)).

## Identifier rules

`[a-z0-9_.-]`, starting with a letter or digit, at most 128 bytes. Namespace
with dots: `vendor.area.name`. Identifiers are forever: workflows store them.
Changing ports or behaviour incompatibly requires bumping the definition's
`version`.

## Custom types

See [type-system.md](type-system.md) for the model. An extension can register
four kinds of types; none needs a change in the engine or in a frontend.

**Enum** — a closed set of variants with stable identifiers and labels:

```rust
registrar.register_type(
    TypeDefinition::enumeration(
        TypeId::from_static("acme.flip_axis"),
        "Flip Axis",
        "The direction in which an image is mirrored.",
        vec![
            EnumVariant::new(VariantId::from_static("horizontal"), "Horizontal"),
            EnumVariant::new(VariantId::from_static("vertical"), "Vertical"),
        ],
    )
    .with_default_variant(VariantId::from_static("horizontal")),
);
// A port of that type, with a default:
InputDefinition::new(PortId::from_static("axis"), "Axis", TypeId::from_static("acme.flip_axis"))
    .with_default(Literal::String("horizontal".into()));
// In the node:
match ctx.input_variant("axis")? { "horizontal" => …, "vertical" => …, _ => … }
```

The engine guarantees that only a declared variant reaches the node. The
desktop inspector shows a selector with the labels. Variant identifiers are
stored in workflows: never rename one. `examples/extensions/ov-ext-example`
(`example.flip_axis`, node `example.image.flip`) is the tested example.

**Structure** — named, typed fields (`TypeDefinition::structure` with
`FieldDefinition`s). Values are built with `Value::structure` and read with
`Value::as_struct`. Tested in `crates/ov-engine/tests/types.rs`.
`registrar.register_struct_nodes(&definition, "Category")` generates the two
nodes users need to work with it: `<type id>.make` (one input per field) and
`<type id>.fields` (one output per field).

A structure can have **invariants**, registered by the extension that owns
the type, before `register_struct_nodes`:

```rust
registrar.register_invariant(
    TypeId::from_static("acme.window"),
    "The width is positive.",
    |value| match value.as_struct().and_then(|s| s.field("width")) {
        Some(Value::Float(width)) if *width > 0.0 => Ok(()),
        _ => Err("the width must be positive".into()),
    },
);
```

The check returns `Err(reason)` when the value breaks the invariant. The
description is shown in the catalog; constants, the generated `make` node
and node outputs that break an invariant are rejected
([type-system.md](type-system.md#invariants)). An invariant for another
extension's type is refused when the registry loads.

**Quantity** — a number with a unit of a dimension
(`TypeDefinition::quantity(id, name, description, Dimension, units)`), for
example a force in N, kN and lbf. `registrar.register_quantity_nodes(&definition,
"Category")` generates the unit enum and the `from_number`, `to_number` and
`convert` nodes. Nodes read a quantity with `Value::as_quantity` and build one
with `Value::quantity(type, magnitude, &unit)`; `QuantityValue::in_unit` and
`base_value` convert. See `example.force` in
`examples/extensions/ov-ext-example/src/force.rs` and
[type-system.md](type-system.md#quantities-and-units).

**Opaque** — any Rust type: implement `CustomValue` for it, register a
`TypeDefinition` with the same `TypeId`, and wrap instances with
`Value::custom(..)`. Override `inspect` to expose named parts to inspectors,
and `equals`/`compare` (together with the declared capabilities) to take part
in generic equality and ordering. See the `Token` type in
`crates/ov-engine/tests/engine.rs` and `example.limits` in the example
extension.

A capability is a promise the registry cannot check: a type that declares
`equatable` must implement `equals`, one that declares `comparable` must
implement `compare`. Generic nodes and functions constrained by a capability
rely on the answer.

### A complete example

`examples/extensions/ov-ext-example/src/dimensions.rs` registers one of each
kind and is used by `examples/dimensional-inspection`:

| Item | Identifier | Shows |
| --- | --- | --- |
| Structure | `example.tolerance`, `example.dimension_report` | fields with defaults; generated `.make` and `.fields` nodes; an invariant on `example.tolerance` |
| Enum | `example.inspection_mode` | a strategy chosen by a variable and compared in an expression (`mode == #every`) |
| Opaque type | `example.limits` | `CustomValue` with `display`, `inspect` and `equals`; the `equatable` capability; no constant form |
| Node | `example.limits.bounds` | reading an opaque input with `Value::downcast_ref` |
| Generic node | `example.list.distinct` | a type parameter constrained to `equatable`, working on lists of any such type, including `example.limits` |
| Functions | `example.limits`, `example.within`, `example.deviation` | structure and opaque parameters and results; failing instead of returning a wrong value |

A type and a function may share a name (`example.limits`): they are
different kinds of identifier.

Ports can use parameterized types (`Type::list(..)`, `Type::optional(..)`)
and nodes can be generic (`NodeDefinition::with_type_param`).

## Resource formats

A type the extension registers can be saved as files and read back
([ADR 0042](adr/0042-persistent-resources.md)). Register a
`ResourceFormatDefinition`: the format's identity and version, the file
suffix (`.name.json`), a size bound, the loader node and its path input,
and a `ResourceCodec`:

- `encode(value, stem)` returns the main file first, then companion files
  with plain file names (`{stem}.template.png`), as bytes;
- `version_of(main)` reads the version a main file declares;
- `decode(main, companion)` reads companions through `companion(name)`
  only, and checks what it reads (integrity, ranges);
- `summarize(value)` gives a name, a checksum and details for people.

The codec never touches the file system: hosts write atomically, refuse to
overwrite, bound sizes, keep companions beside the main file and verify
by reading back. A loader node calls `ov_core::read_resource` with the
same definition. `examples/extensions/ov-ext-example/src/tolerance_file.rs`
is a complete example.

## Datasets and evaluation

`registrar.register_data(contribution)` adds a part to the dataset service
(`ov-data`) and the evaluation service (`ov-eval`). Neither service knows
the part: it is found by its id, which starts with the extension's
namespace, listed with its description and parameters, and called contained
(a panic is an error with a code).

| `DataContribution::…` | What it is | Signature |
| --- | --- | --- |
| `field` | a metadata field others can use: kind, unit, range | a `MetadataField` |
| `rule` | a check of one sample and its annotations | `(&Sample, &AnnotationSchema, Shapes, &Parameters) -> Vec<Finding>` |
| `analyzer` | an analysis of many samples, read one at a time | `(AnalysisInput) -> Result<Analysis, DataError>` |
| `metric` | numbers comparing predictions with the ground truth | `(&MetricInput) -> Result<Vec<MetricResult>, DataError>` |
| `transformation` | a controlled change of an image; `with_effects` says what it may do to annotations | `(&Image, &Parameters, seed) -> Result<Transformed, DataError>` |
| `study` | an analysis of the records of a measurement study | `(&[MeasurementRecord], &Parameters) -> Result<Analysis, DataError>` |
| `report` | a report written as text, with the extension of its files | `(&serde_json::Value) -> Result<String, DataError>` |
| `format` | an exchange format: reading, writing or both | a `DatasetFormat` |
| `storage` | where the objects of a dataset are kept | `(&Path, &Parameters) -> Result<Arc<dyn ObjectStore>, DataError>` |

Parameters are declared as `MetadataField`s (`with_parameters`): the
services check them before the call, and frontends draw a form from them.

**Annotation types are data types.** There is no separate registration: a
type with an overlay can be the geometry of an annotation, is drawn by it
and edited through its handles. Four optional functions of the overlay say
the rest: `with_mapping` how a value follows a change of the plane (without
it, a transformed image cannot carry it along), `with_area` which pixels it
covers (otherwise those inside its outlines), `with_painting` how it is made
from pixels (a brush), `with_removal` what removing a handle does (a
vertex).

**A metric without a value says so.** `MetricResult::value` is `None` with
a reason in `undefined` when it is not defined (no samples, no positives);
a zero in its place would be read as a result.

**A transformation that moves pixels returns its mapping.** Annotations are
carried along by it; what was covered up is given in `occluded`.

## Expression functions

A function is something an [expression](expressions.md) can call. It has a
typed signature and a pure implementation:

```rust
registrar.register_function(
    FunctionDefinition::new(FunctionId::from_static("acme.gauge.deviation"), core_types::FLOAT)
        .with_description("Distance of a measurement from its nominal value.")
        .with_param("measured", core_types::FLOAT)
        .with_param("nominal", core_types::FLOAT),
    |args| match args {
        [Value::Float(measured), Value::Float(nominal)] => Ok(Value::Float((measured - nominal).abs())),
        _ => Err(FunctionError::new("called with arguments that do not match its signature")),
    },
);
```

- **Name.** Dot-separated words of lowercase letters, digits and `_`, each
  starting with a letter. Prefix it like your other identifiers; unprefixed
  names are used by the standard library. A name belongs to the extension
  that registered it first: another extension registering it is refused
  (`FunctionOwned`).
- **Overloads.** Registering the same name again in the same extension adds a
  signature (`abs` for integers and for floats). A call picks the first
  signature its argument types match exactly, else the first they convert to
  implicitly.
- **Generic signatures.** `with_type_param(TypeParameter::new(t, "Value")
  .with_constraint(Capability::Comparable))` and `Type::var(t)` in parameters
  and result. Every type parameter must occur in a parameter type, so that a
  call determines it.
- **Arguments** arrive with exactly the declared types, already converted.
  The length and types need not be re-validated beyond the `match`.
- **Result.** Must be a value of the declared result type; anything else, and
  any non-finite float, fails the evaluation.
- **Errors.** Return `FunctionError` for what cannot be computed (a negative
  square root, an empty list). The message is shown to the user with the
  function's name and position. Never return a placeholder value.
- **Purity.** A function may be called at compile time (constant folding),
  any number of times, on any thread. It must not have side effects, keep
  state, block, or depend on anything but its arguments.
- **Panics** are not caught per call. Return an error instead.

Functions appear in `ov nodes`, in the session's `Catalog.functions` and in
the editor's completion list without any frontend change.

## Bringing an extension into the applications

`openvision.codes` (`crates/ov-codes`) is the worked example of an
extension that is not part of the standard library: it depends on
`ov-core` only (plus its own third-party library), declares the
standard library as a requirement (it uses `std.point2d`), and reaches
every interface without a line of code for it in the engine, the
session or the frontend:

1. **A crate** depending on `ov-core` that implements `Extension`:
   a manifest (id, version, requirements) and `register` (types, nodes,
   overlays, expression functions). Unit tests run its nodes through
   `ExecContext` like the engine does.
2. **Each application composes its registry** — the one place that names
   extensions: `build_registry` in `crates/ov-cli/src/main.rs`,
   `ov_mcp::registry` and the desktop shell's registry
   (`apps/desktop/src-tauri/src/lib.rs`) each call
   `registry.load(&ov_codes::CodesExtension)`. A host of its own does
   the same.
3. **Everything else follows from the catalog**: `ov nodes` lists the
   nodes and functions, MCP's `search_catalog` finds them, the desktop
   draws the nodes with the generic renderer and its inspector, the
   expression editor completes the functions, values of the extension's
   types draw through its overlay, and workflows, test suites, datasets
   (`ov batch`), benchmarks and patches use them like built-ins.
4. **Evidence**: `examples/industrial-inspection` uses the extension's
   node (`codes.read`) and function (`codes.gs1_check`) in a workflow
   checked by a CLI test suite and `ov batch`, an MCP test that edits,
   runs, benchmarks and batches it
   (`an_agent_inspects_edits_and_benchmarks_the_industrial_demonstration`),
   and a CLI test that reads its typed results
   (`the_industrial_demonstration_reports_its_evidence`); the desktop
   scenario `e2e/inspection.mjs` runs it in the built application and
   draws its code outline through the extension's overlay.

### What the two proof extensions cover (M6-I review, tensors added in M6.5-A)

Both depend on `ov-core` only and use public contracts; nothing in the
engine, the session or the frontend names them.

| SDK contribution | `openvision.codes` | `ov-ext-example` |
| --- | --- | --- |
| Registration, manifest, requirements | yes (requires `openvision.std`) | yes |
| Types (structures, enumerations) | `codes.code`, `codes.symbology` | `example.tolerance`, `example.annulus`, `example.force`, `example.dimension_report` … |
| Nodes with parameter metadata (defaults, ranges, advanced) | `codes.read` | `example.contrast_map`, `example.image.flip`, `example.ring_check` … |
| Geometry outputs in a frame | code points and centre (`std.point2d`) | `example.annulus` vertices (`List<std.point2d>`) |
| Diagnostic outputs (ADR 0045) | — | `histogram` (full only) |
| Plot contributions (ADR 0043) | — | dimension report plot |
| Overlay contributions | code outline | four overlays (annulus, component result …) |
| Resources, import and export (ADR 0042) | — | tolerance files |
| Calibration (ADR 0063, SDK 0.12) | — | a target of its own with its detector (`example.target.find_discs`), an estimator (`example.calibration.median_scale`) and a measurement (`example.measure.straightness`) on the types of `openvision.calibration`, built by name through `ExecContext::structure`; the studio and the command line find them by their inputs and outputs ([calibration.md](calibration.md)) |
| Resource sources (ADR 0057, SDK 0.10) | — | `example.tolerance` is created from a drawing callout in a text file (`12.5 +0.1 -0.05`), with a `line` option and a summary table |
| Presets and starter workflows (ADR 0058, SDK 0.11) | — | the tolerance source offers the preset `second_line` and a starter workflow that checks a measured value against the callout |
| Inference backends (ADR 0047, SDK 0.7) | — | `example.reference`: a deterministic interpreter of `example.program` files (not a neural network), with an unavailable device and external data |
| Inference decoders (ADR 0058) | — | `example.decode.margin` decides a class by the margin between the two best scores; the model resource `examples/extension-decoder/brightness_margin.ovmodel.json` names it as its decoder, and its starter workflow runs from the CLI, the desktop (`e2e/onnx.mjs`) and MCP. A decoder is an ordinary node: nothing in the engine or in `openvision.ai` names it |
| Tensors (ADR 0046, SDK 0.6) | — | `example.tensor.histogram` makes a `u32` tensor, `example.tensor.dominant_level` reads one in place (`as_host_slice`) |
| Datasets and evaluation (SDK 0.13) | — | `example.data` (`src/datasets.rs`): the field `example.tool_hours`, the check `example.rule.on_ring`, the analysis `example.analysis.tool_wear`, the metric `example.metric.cost`, the transformation `example.transform.side_light`, the study analysis `example.study.tool_wear`, the report `example.report.verdict`; `example.annulus` is an annotation type by its overlay and mapping. `crates/ov-eval/tests/extension.rs` uses all of them in a dataset and a study |
| Training backends (ADR 0070, SDK 0.14) | — | `example.training` (`src/training_backend.rs`): `example.linear`, one weight per pixel and class, really learned by gradient descent in this process, with checkpoints, resuming, and a model only the example inference backend reads. The whole way from pictures to a released model runs with it from the command line (`crates/ov-cli/tests/train.rs`), MCP (`crates/ov-mcp/tests/training.rs`) and the Studio (`e2e/training.mjs`) |
| Choosing samples (ADR 0072, SDK 0.14) | — | `example.selector.wanted_class` rates how likely a sample is one of a class one wants more of |
| Searching settings (ADR 0077, SDK 0.15) | — | `example.search.bisect` looks beside the best trial; `example.metric.cost` is an objective |
| Work prepared once (`ov_core::memo::Memo`, SDK 0.15) | — | `example.image.tone` keeps the table of a gamma: five runs, one table |
| Previews on a smaller picture (ADR 0079, SDK 0.15) | — | `example.contrast_map`: its `reach` shrinks with the picture; `example.image.invert`, `example.image.tone` |
| What a value is and holds (`CustomValue::{content_key, memory}`, SDK 0.15) | — | `example.contrast_map`: a profile reports its field |
| Comparing resources (`ResourceCodec::compare`, SDK 0.15) | — | two tolerance files: which limit accepts more parts now |
| Expression functions, agent tools | `codes.gs1_check` | five functions, one agent tool |
| CLI, MCP, desktop | suite, batch, MCP test, `e2e/inspection.mjs` | CLI and MCP tests, `e2e/dimensional-inspection.mjs` |

### Compiled in, loaded at run time, isolated

- **Compiled into the applications — what exists.** An extension is a Rust
  crate linked into each application, which loads it into its registry at
  start (step 2 above). Adding one means rebuilding the application. This
  is how every extension of M1–M6 works, OpenCV included (its native
  library is optional at build time, ADR 0034).
- **Dynamically loadable native extensions — not available.** Loading a
  shared library without recompiling needs a stable C ABI over the plain
  data definitions and the id-based `ExecContext`; planned for M11.
- **Isolated extensions (WebAssembly, external processes, Python) — not
  available.** Planned for M11, with the containment that in-process
  panics have today (ADR 0017) replaced by process or sandbox boundaries.

No OpenVision document should describe an extension as "plugged in" at run
time before M11.

## Stability

Nothing is stable before 1.0. The contracts are nevertheless shaped for a
future C ABI: definitions are plain data, and `ExecContext` is an id-based
accessor interface.
