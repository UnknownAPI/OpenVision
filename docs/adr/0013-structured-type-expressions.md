# ADR 0013 — Structured type expressions

Status: accepted (milestone 2).

## Context

Milestone 1 identified a type by a registered `TypeId` and nothing else.
That cannot express `List<Float>`, `Optional<Image>`, a generic port `T`, an
enum with variants or a structure with fields. The type model is consulted by
the compiler, the validator, the extension SDK, the expression language and
the frontend, so its representation has to be decided once.

## Alternatives

1. **Formatted strings** (`"core.list<core.float>"`) as the canonical form.
   Cheap to store, but every consumer needs a parser, comparison depends on
   formatting, and the frontend would re-implement the grammar.
2. **One registered `TypeId` per instantiation** (`list_of_float`). Keeps the
   old model but makes generic nodes impossible: the set of instantiations is
   unbounded and nothing relates `list_of_float` to `float`.
3. **Interned type handles** (an arena of type nodes, handles are integers).
   Fast comparison, but handles are meaningless outside one process, so a
   second, serializable form is needed anyway, and the arena becomes shared
   mutable state between registry, compiler and executor.
4. **A recursive value type** — a registered *type constructor* applied to
   arguments, or a type variable.

## Decision

Alternative 4. `ov_core::Type` is

```text
Type = Named(TypeId)                    core.float
     | Applied { type: TypeId, args }   core.list<core.float>
     | Var { var: TypeVarId }           t   (signatures only)
```

- A `TypeDefinition` is the *stable definition*: identifier, display
  metadata, parameters (its arity), a `TypeKind` describing its value shape
  (scalar, enum with variants, struct with fields, list, optional, opaque)
  and declared capabilities. A `Type` is a *reference* to definitions.
  A type without variables is *concrete*.
- JSON: a plain type is its identifier string, so every milestone-1 document
  remains valid; an applied type is `{"type": id, "args": [...]}`; a variable
  is `{"var": id}`. `Applied` with no arguments is normalised to `Named` on
  construction and on deserialization, so equal types compare equal.
- Display strings such as `core.list<core.float>` are for messages only.
- Types are compared structurally by value. They are small (depth is limited
  to 16) and compared at compile time; the executor compares the type stored
  inside a value with the type recorded in the plan, without allocation.
  Interning can be added behind `Type` later if profiles ask for it.
- The set of value *shapes* is closed and lives in `ov-core`
  (scalar, enum, list, optional, struct, image, opaque custom value); the set
  of *types* is open. `core.list` and `core.optional` are registered by the
  core extension like `core.int`. An extension adds enums, structs and opaque
  types, including opaque types with parameters (`Point2D<Frame>`).
- Type identity is nominal for enums, structs and opaque types — two structs
  with the same fields are different types — and structural for the
  built-in constructors (`List<T>` is the same type wherever it is written).
- Capabilities (`equatable`, `comparable`, `numeric`, `hashable`,
  `serializable`) are declared for scalar and opaque types and derived for
  enums, structs, lists and optionals. Generic signatures constrain type
  variables by capability.

Not included, deliberately: tuples, maps, results and fixed-length arrays
(the representation admits them as further constructors; see the roadmap),
struct or enum definitions with type parameters, higher-kinded or dependent
types, subtyping, and any dynamically typed `Any`.

## Consequences

- `InputDefinition::ty`, `OutputDefinition::ty`, workflow inputs and outputs
  change from `TypeId` to `Type`; `Value::value_type` returns a `Type`. The
  SDK version becomes 0.2.0.
- Constants are decoded *against the expected type* (`Registry::
  value_from_literal`): the JSON string `"binary"` is an enum variant where an
  enum is expected and text where a string is expected. A constant is never
  typed by its spelling alone.
- The plan contains concrete types only; unresolved variables are compile
  errors.
- Values produced by nodes are checked against the plan: the type tag is
  always compared, and enum variants and struct fields are verified with a
  check compiled from the registry once per plan.

## Open questions

- Variance and implicit conversion inside constructors (`List<Int>` where
  `List<Float>` is expected) are not provided; an explicit conversion node is
  required.
- Recursive structures need indirection through an identifier and are
  rejected for now.
