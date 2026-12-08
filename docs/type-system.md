# Type system

## Implemented

### Type identity

A type is a registered `TypeDefinition { id, display_name, description }`.
Ports, workflow inputs and outputs refer to types by `TypeId`.

Built-in types, registered by `CoreExtension` through the public registrar:

| Id | Rust representation |
| --- | --- |
| `core.bool` | `bool` |
| `core.int` | `i64` |
| `core.float` | `f64` |
| `core.string` | `Arc<str>` |
| `core.image` | `Image` |

### Runtime values

```rust
enum Value { Bool, Int, Float, String, Image, Custom(Arc<dyn CustomValue>) }
```

Built-in kinds are native variants — no JSON, no boxing for scalars. An
extension type implements `CustomValue` (its `TypeId`, `as_any` for
downcasting, a display string) and travels as `Value::Custom`. Values are
immutable and cheap to clone ([ADR 0002](adr/0002-value-representation.md)).

### Compatibility and conversions

A source may feed a target when the types are identical or an **implicit**
conversion is registered. Extensions register conversions with
`Registrar::register_conversion(from, to, implicit, fn)`. The only built-in
one is `core.int → core.float`. Explicit (non-implicit) conversions can be
registered and looked up, but nothing inserts them automatically.

The compiler records conversions in the plan; the executor applies them. The
engine verifies at run time that every node output has its declared type.

### Literals

Constants in workflow files are `Literal`s: bool, int, float, string. A JSON
number without a fraction is an int, otherwise a float; implicit conversion
adapts `128` bound to a float port.

### Images

See [ADR 0005](adr/0005-image-ownership.md). `Image` is an immutable,
reference-counted buffer with width, height, `PixelFormat` (`gray8`, `rgb8`,
`rgba8`, interleaved) and stride. Cloning shares pixels. Serializing a `Value`
holding an image yields metadata only.

## Planned

- **Parameterised types**: `list<T>`, `optional<T>`, maps, tuples, structs;
  generic node signatures. Requires port types to become type *expressions*
  rather than plain ids. Design is the first task of milestone 2.
- **Enum types** with declared choices (for mode selectors in the inspector).
- **Geometry** (point, line, circle, polygon, contour) carrying a coordinate
  frame id; **transforms** between frames; **measurements** with unit and
  optional uncertainty. Frames will be part of the type system so that mixing
  geometry from different frames can be rejected or converted explicitly.
- **Images**: more bit depths, float, Bayer, planar layouts, views/regions
  sharing a parent buffer, external (camera) buffers, pooling, frame metadata.
- **Device and resource handles** as non-serializable types.
- Per-type validation, serialization, inspectors and versioned migration.
