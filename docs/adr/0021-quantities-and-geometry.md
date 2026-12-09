# ADR 0021 — Quantities, units and geometry types

Status: accepted (milestone 4, increment M4.1).

## Context

Milestone 4 makes space and units part of the platform ("space and units
are architecture", [product-vision.md](../product-vision.md)). Before frames,
fixtures and regions can exist, the type system needs two things it lacks:

1. **Physical quantities.** A float that means millimetres in one place and
   degrees in another is the classic source of inspection bugs. A value has
   to carry its unit, conversions between units of one dimension have to be
   exact and automatic, and connecting a length to an angle has to be a
   compile-time error.
2. **Geometry.** Points, lines, circles, rectangles and polygons that flow
   through the existing type system (lists, optionals, subgraphs, generic
   nodes, constants, the catalog), and whose constructors enforce documented
   invariants (a circle's radius is never negative).

Constraints from the architecture: no type may be special-cased in
`ov-core` or `ov-engine` (invariant 2); the frontend renders values from
the type's `kind` alone; constants are literals decoded against the
expected type; workflow files must stay compatible.

## Alternatives

**Quantities**

1. *A structure `{value: float, unit: enum}` per quantity type, defined in
   `ov-std`.* Works with today's type system, literals and editors. But the
   conversion factors live in node code, not in the catalog, so neither the
   compiler, nor a frontend, nor an agent can know that `mm` and `in` are
   both lengths or how they relate; comparing two values requires a node.
2. *An opaque custom value.* Has no constants, so a tolerance cannot be
   written in a workflow.
3. *Dimension as a type argument (`core.quantity<dim.length>`).* Dimension
   identity becomes structural, but dimensions are not types, and
   arithmetic on exponents is not expressible in type unification.
4. *A new value shape, `quantity`, in `ov-core`; quantity types are
   registered like enums and structures, each declaring a dimension and its
   units as data.*

**Geometry**

1. *New built-in value variants (`Value::Point`, …).* Fast, but closes the
   set of geometry to what the core ships and needs editors per variant.
2. *Opaque custom values.* No constants, no generic editing.
3. *Structure types registered by `ov-std`, plus a general mechanism for
   type invariants.*

## Decision

Quantities: alternative 4. Geometry: alternative 3.

### Quantities

- `ov-core` defines a closed set of **base dimensions**: `length`, `mass`,
  `time`, `current`, `temperature`, `amount`, `luminous_intensity` (the SI
  set), plus `angle` and `pixel`. Angle is a base dimension so that degrees
  can never be added to millimetres; pixel is one so that a distance in an
  image cannot be used as a physical length without a calibration (M4.6,
  M7). A `Dimension` is a map from base dimension to a non-zero integer
  exponent (`{"length": 2}` is an area).
- `TypeKind::Quantity { dimension, base_unit, units }`. Each `UnitDefinition`
  has a stable `id` (`mm`), a `symbol` for display (`mm`, `µm`, `°`), a
  display name and a `factor` to the base unit (`mm`: 0.001 of `m`). The
  base unit has factor 1. Units are linear: there is no offset, so degrees
  Celsius are not representable (deliberately; see open questions).
- Any extension may register quantity types. Identity is nominal: two
  quantity types with the same dimension are different types and never
  convert implicitly.
- `Value::Quantity` holds the type, the magnitude *as written*, the unit and
  its factor. Converting to another unit of the same type is a
  multiplication by the ratio of the factors. Equality and ordering compare
  the values in the base unit. Capabilities: equatable, comparable,
  serializable and the new `quantity`; not numeric (multiplying two lengths
  is not a length) and not hashable (floats).
- Constants: `{"value": 2.5, "unit": "mm"}`. The unit is required: a bare
  number is rejected where a quantity is expected, which is what makes units
  explicit. The unit is kept, so a constant written in millimetres stays in
  millimetres when the file is written back.
- The compiler reports `dimension-mismatch` when a source or a generic
  argument is a quantity of another dimension than expected, and
  `type-mismatch` for a different quantity type of the same dimension. The
  expression checker does the same for `+`, `-`, comparisons and equality.
- `Registrar::register_quantity_nodes` derives, per quantity type, an enum
  of its units (`<type>.unit`) and two nodes: `<type>.from_number` and
  `<type>.to_number`. Generic nodes in `ov-std` operate on any quantity
  (`std.quantity.*`, constrained by the `quantity` capability).
- Expressions: `+` and `-` between values of one quantity type, `*` and `/`
  by a number, `/` between two values of one quantity type (a number),
  unary `-`, comparisons. Products and quotients of *different* dimensions
  are not implemented: they need a type that the registry derives from
  dimension arithmetic, which is left for the measurement increment (M4.6).

### Type invariants

- `Registrar::register_invariant(type, description, check)` attaches a
  check to a structure type. The descriptions are listed in the catalog
  (`TypeDefinition::invariants`), so the invariants are documented where the
  type is described.
- Checked when a constant is decoded (`value_from_literal`), when a
  generated `<type>.make` node builds a value (a failure is `invalid_input`,
  which a workflow may handle), and on every node output and supplied
  workflow input through `ValueCheck` (a failure there is a contract
  violation by the node, `internal`). Invariant checks are extension code
  and run inside `catch_unwind`.

### Geometry

Registered by `ov-std` as structure types with invariants: `std.point2d`,
`std.vector2d`, `std.segment2d`, `std.line2d` (a point and a non-zero
direction), `std.circle`, `std.rectangle` (axis-aligned), `std.rotated_rectangle`
and `std.polygon`. Coordinates and lengths are floats in the units of the
coordinate system they are expressed in; frames, which will name that
system and its unit, are M4.2. Angles are `std.angle` quantities, because an
angle does not depend on the scale of the coordinate system and degree/radian
confusion is exactly what quantities prevent.

## Consequences

- `Value`, `TypeKind`, `Capability` and `ValueSummary` gain a variant; this
  breaks exhaustive matches in extensions, so the SDK version becomes 0.3.0.
- The workflow format does not change (version 3). Older files contain no
  quantity constants and load unchanged.
- The frontend gains one generic editor (a number and a unit selector) and
  one summary format; nothing per quantity type.
- Geometry operations are ordinary nodes. Overlays, frames and ROIs build
  on these types in later increments.

## Open questions

- Affine units (°C, °F) and logarithmic units (dB).
- Derived types for products and quotients of quantities (length × length →
  area) and how the registry chooses among several registered types of one
  dimension.
- Quantities as coordinates of geometry once frames carry a unit.
- Units added by one extension to another extension's quantity type.
- Quantity literals in the expression language (`2.5 mm`).
