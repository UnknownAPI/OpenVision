# Type system

Everything on this page is implemented unless it is under "Planned".
The design decision and its alternatives are in
[ADR 0013](adr/0013-structured-type-expressions.md).

## Type expressions

Ports, workflow inputs and outputs, structure fields and type arguments all
carry a `Type`:

| Form | Rust | JSON | Example |
| --- | --- | --- | --- |
| Plain type | `Type::Named(TypeId)` | `"core.float"` | a float |
| Applied constructor | `Type::Applied { ctor, args }` | `{"type": "core.list", "args": ["core.float"]}` | list of floats |
| Type variable | `Type::Var { var }` | `{"var": "t"}` | a generic node's `T` |

Types nest (`List<Optional<acme.tolerance>>`), up to `MAX_TYPE_DEPTH` (16)
levels. A plain type is written as a bare string, so every type written by
Milestone 1 is still valid. Type variables may only appear in node
definitions; a workflow file never contains one.

## Type definitions

A `TypeDefinition` is plain data registered by an extension: `id`,
`display_name`, `description`, `params` (for a constructor), `kind` and
`capabilities`. The kind tells the engine and the frontends how values look:

| Kind | Values | Who may register it |
| --- | --- | --- |
| `scalar` (`bool`, `int`, `float`, `string`) | native `Value` variants | core only |
| `enum` — ordered `variants` (id, label, description) and a `default` | `Value::Enum` | any extension |
| `struct` — ordered `fields` (id, label, type, optional default) | `Value::Struct` | any extension |
| `list` — one parameter | `Value::List` | core only (`core.list`) |
| `optional` — one parameter | `Value::Optional` | core only (`core.optional`) |
| `quantity` — a `dimension`, its `units` and the `base_unit` | `Value::Quantity` | any extension |
| `opaque` | `Value::Image`, `Value::Custom` | any extension |

Built-in types, registered by `CoreExtension` through the public registrar
like any other: `core.bool`, `core.int`, `core.float`, `core.string`,
`core.image`, `core.list<T>`, `core.optional<T>`.

Tuples, maps and result types are **not** implemented (see Planned).

### Capabilities

`Capability`: `equatable`, `comparable`, `numeric`, `hashable`,
`serializable`, `quantity`, `enumeration`. Scalar and opaque types declare them. For the
other kinds the registry derives them and ignores what the definition says:

- quantity: equatable, comparable, serializable, quantity (not numeric: a
  length is not a number; not hashable: values in different units can be
  equal);
- enum: equatable, hashable, serializable, enumeration (M6.5: lets a
  generic function such as `to_string(value: t)` accept any enum and refuse
  a structure);
- struct: equatable/hashable/serializable if every field is; never comparable;
- list: equatable/comparable/hashable/serializable if the element is (never
  quantity or enumeration);
- optional: as its inner type (none orders before any present value).

`Registry::capabilities(&Type)` answers for any concrete type. Type
parameters of generic nodes and of type constructors can require
capabilities (`TypeParameter::with_constraint`).

## Runtime values

```rust
enum Value {
    Bool(bool), Int(i64), Float(f64), String(Arc<str>), Image(Image),
    Enum(Arc<EnumValue>), List(Arc<ListValue>), Optional(Arc<OptionalValue>),
    Struct(Arc<StructValue>), Quantity(Arc<QuantityValue>),
    Custom(Arc<dyn CustomValue>),
}
```

Values are immutable and cheap to clone: composites are reference-counted,
so placing an image in a list or a structure shares its pixels and never
copies them (tests `images_inside_composites_share_their_pixels`,
`updating_a_struct_field_shares_the_other_fields`). "Updating" a structure
(`StructValue::with_field`) creates a new value that shares the untouched
fields.

- A list knows its element type, so an empty list is still typed.
  `Value::list` refuses items of another type.
- An optional is either `some(value)` or `none(inner type)`. Absence is a
  value of the optional type, not a missing input and not an invalid result.
- An enum value is a `(TypeId, VariantId)` pair; nodes read it with
  `ctx.input_variant("port")`.
- `Value::try_eq` / `try_cmp` compare structurally and return `None` when the
  type does not support it. Floats compare by IEEE total order, so NaN equals
  itself and sorting is deterministic.
- An opaque extension value implements `CustomValue`; it can expose named
  parts for display (`inspect`) and opt into equality and ordering.

## Constants (literals)

Constants in workflow files, defaults and test suites are `Literal`s — JSON
`null`, booleans, numbers, strings, arrays and objects — decoded **against
the expected type** by `Registry::value_from_literal`:

| Type | Literal |
| --- | --- |
| bool / int / float / string | the JSON scalar; an integer is accepted for a float |
| enum | the variant identifier as a string: `"binary_inverse"` |
| list | array of element literals |
| optional | `null` for none, otherwise the inner literal |
| struct | object keyed by field id; a missing field takes its default, or none if optional; unknown fields are errors; the type's invariants must hold |
| quantity | `{"value": 2.5, "unit": "mm"}`; the unit is required, a bare number is rejected with a hint |
| opaque (image, custom) | none — such a type has no constants |

A literal that does not fit is rejected with the path of the offending part
(for example ``at `[2].nominal`: …``). `Registry::default_value` and
`literal_from_value` go the other way.

## Compatibility and conversions

A source may feed a target when the types are identical or an **implicit**
conversion is registered (`Registrar::register_conversion`). The only
built-in one is `core.int → core.float`. Conversions apply between plain
types only: a `List<Int>` does not silently become a `List<Float>`.

## Generic nodes and inference

A node definition can declare type parameters and use them in its ports:

```rust
NodeDefinition::new(id, "First")
    .with_type_param(TypeParameter::new(t, "Element").with_constraint(Capability::Comparable))
    .with_input(InputDefinition::new(items, "Items", Type::list(Type::var(t))))
    .with_output(OutputDefinition::new(first, "First", Type::optional(Type::var(t))))
```

For every generic node instance the compiler resolves each parameter:

1. An explicit choice in the workflow (`"type_args": {"t": "core.float"}`)
   fixes the parameter.
2. Otherwise input ports are unified, in declaration order, with the types of
   what is bound to them (connections, workflow inputs).
3. A parameter bound directly by a port may widen through an implicit
   conversion (int and float inputs resolve to float).
4. A scalar constant contributes its natural type only as a last resort.

Inference flows forward only: a node never takes its type from what consumes
its outputs. The result (`NodeTypes`) is reported per node; frontends display
it and never infer types themselves. Nodes ask for their resolved output
types with `ctx.output_type("port")`, e.g. to create an empty typed list.

Diagnostics: `type-conflict`, `unresolved-type-parameter`,
`constraint-not-satisfied`, `unknown-type-parameter`, `invalid-type` (see
[execution-model.md](execution-model.md)). A plan is only produced when every
port of every node has a concrete, valid type.

## Quantities and units

Design: [ADR 0021](adr/0021-quantities-and-geometry.md). A quantity type
(`TypeDefinition::quantity`) has a `Dimension` — exponents over the base
dimensions `length`, `mass`, `time`, `current`, `temperature`, `amount`,
`luminous_intensity`, `angle` and `pixel` — and a list of `UnitDefinition`s (stable
`UnitId`, symbol, name, factor to the base unit). Exactly one unit has factor
1: the base unit. Different quantity types are different types even with the
same dimension; a connection between quantity types of different dimensions
is reported as `dimension-mismatch`, not `type-mismatch`.

A `QuantityValue` keeps the magnitude **and the unit as written**, so a
workflow shows `2.5 mm` where it was written in millimetres. Equality and
ordering compare the values converted to the base unit; because conversions
are floating point, compare measured values with a tolerance rather than
`==`. Affine units (degrees Celsius) are not supported.

`Registrar::register_quantity_nodes(&definition, "Category")` generates, for
a quantity type `t`: the enum `t.unit` (one variant per unit) and the nodes
`t.from_number` (number and unit → quantity), `t.to_number` (quantity and
unit → number in that unit) and `t.convert` (same quantity, other unit).
The standard library registers `std.length`, `std.area`, `std.angle`,
`std.time`, `std.pixel_length` and `std.pixel_area` and generic
`std.quantity.*` arithmetic nodes ([standard-library.md](standard-library.md));
the example extension registers `example.force` with an SDK-only dimension
(mass·length·time⁻²).

## Invariants

A structure type can have **invariants**: conditions every value must meet
(`Registrar::register_invariant(type, description, check)`, only for struct
types of the same extension). The descriptions are listed in the catalog
(`TypeDefinition::invariants`). They are checked where values are built:
when a literal is decoded (a constant that breaks one is rejected at compile
time), by the generated `make` node (error kind `invalid_input`, recoverable) and by the
run-time check of node outputs (`invalid-value`, an internal error). A
panicking check counts as violated. Geometry types use them: a circle's
radius is positive and finite, a line's direction is not zero, a polygon has
at least three vertices.

## Run-time checks

The plan stores the concrete type of every output and workflow input
together with a precompiled `ValueCheck`. The executor verifies each node
output against it — including enum variants, list elements and structure
fields, quantity units and invariants — so a node that returns a value of
the wrong shape fails with `invalid-value` instead of handing it on.

## Frontend

The catalog carries every type definition. The desktop editor renders
editors and inspectors from the `kind` alone (enum → selector, list → rows,
optional → presence toggle, struct → field form, quantity → number and unit
selector, recursively), so a type from a new extension needs no frontend code. See [desktop.md](desktop.md).

## Images

See [ADR 0005](adr/0005-image-ownership.md). `Image` is an immutable,
reference-counted buffer with width, height, `PixelFormat` (`gray8`, `rgb8`,
`rgba8`, interleaved) and stride. Cloning shares pixels. Serializing a `Value`
holding an image yields metadata only, at any nesting depth. Each image also
carries spatial metadata — its coordinate frame, the position of pixel (0, 0)
in that frame and the source (acquisition identity) — which can change
without copying pixels ([ADR 0023](adr/0023-fixtures-and-image-metadata.md)).

## Planned

- Tuples, maps and result types; type aliases; structure types defined in a
  workflow or project rather than by an extension.
- Explicit conversion nodes inserted on request; conversions between
  parameterized types.
- Contours and coordinates as quantities. Planar geometry with coordinate
  frames and similarity transforms is implemented (`std.point2d` …
  `std.polygon`, `std.transform2d`, `std.frame_tree`; see
  [standard-library.md](standard-library.md) and ADR 0022).
- **Measurements** with optional uncertainty; affine units; products of
  quantities across dimensions.
- **Images**: more bit depths, float, Bayer, planar layouts, views/regions
  sharing a parent buffer, external (camera) buffers, pooling, frame metadata.
- **Device and resource handles** as non-serializable types.
- Versioned migration of type definitions.
