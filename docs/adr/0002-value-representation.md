# ADR 0002 — Runtime value representation

Status: accepted (2026-12-08)

## Context

Values on connections must be strongly typed, cheap to pass, and extensible
by third parties. Images must not be serialized or copied in transit.

## Alternatives

1. `serde_json::Value` everywhere — trivially extensible, but untyped, slow,
   and wrong for images.
2. `Box<dyn Any>` for everything — extensible, but every scalar access is a
   downcast and nothing is inspectable.
3. A closed enum — fast and inspectable, but extensions cannot add types.
4. An enum of built-in kinds plus one open variant for extension types.

## Decision

Option 4: `enum Value { Bool, Int, Float, String, Image, Custom(Arc<dyn
CustomValue>) }`. Type identity is a `TypeId` string, obtained from any value
with `value_type()`. Values are immutable; cloning shares large payloads.

`Value` implements `Serialize` as a *summary* (scalars exactly; images and
custom values as metadata). There is deliberately no `Deserialize`: constants
in files are `Literal`s, a separate four-variant type.

## Consequences

- Scalars need no allocation; images are one `Arc` clone.
- Extension types are first-class in type checking (proven by test) but
  opaque to the engine: no serialization or inspection beyond `display()`.
- Adding a built-in variant is a breaking change for exhaustive matches in
  extensions.

## Open questions

- Which geometry kinds become built-in variants and which stay custom.
- How custom values cross a C ABI / WebAssembly / process boundary (likely an
  optional serialization capability on the type definition).
- Representation of lists and other parameterised types.
