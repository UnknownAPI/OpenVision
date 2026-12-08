# Extension SDK

The SDK is the `ov-core` crate. **Implemented:** statically linked Rust
extensions. Other modes are planned; see [architecture.md](architecture.md).

SDK version: `ov_core::SDK_VERSION` (currently 0.2.0). Before 1.0 a minor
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
| Data types: enums, structures, opaque types | `register_type` | implemented |
| Conversions (implicit or explicit) | `register_conversion` | implemented |
| Nodes | `register_node` | implemented |
| Devices, protocols, compiler passes, UI contributions, … | — | planned |

Manifests carry id, name, version, SDK version, licence and description.
Dependencies between extensions and declared permissions are planned; they
are not in the manifest yet because nothing would enforce them.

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
  `processing`, `cancelled`, `internal`.
- Never mutate inputs. Images are immutable; produce a new one.
- Resolve relative file paths with `ctx.resolve_path`.
- Declare capabilities truthfully. A node that reads a file or device is not
  `deterministic`; one that writes anything has `side_effects`.

## Identifier rules

`[a-z0-9_.-]`, starting with a letter or digit, at most 128 bytes. Namespace
with dots: `vendor.area.name`. Identifiers are forever: workflows store them.
Changing ports or behaviour incompatibly requires bumping the definition's
`version`.

## Custom types

See [type-system.md](type-system.md) for the model. An extension can register
three kinds of types; none needs a change in the engine or in a frontend.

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

**Opaque** — any Rust type: implement `CustomValue` for it, register a
`TypeDefinition` with the same `TypeId`, and wrap instances with
`Value::custom(..)`. Override `inspect` to expose named parts to inspectors,
and `equals`/`compare` (together with the declared capabilities) to take part
in generic equality and ordering. See the `Token` type in
`crates/ov-engine/tests/engine.rs`.

Ports can use parameterized types (`Type::list(..)`, `Type::optional(..)`)
and nodes can be generic (`NodeDefinition::with_type_param`).

## Stability

Nothing is stable before 1.0. The contracts are nevertheless shaped for a
future C ABI: definitions are plain data, and `ExecContext` is an id-based
accessor interface.
