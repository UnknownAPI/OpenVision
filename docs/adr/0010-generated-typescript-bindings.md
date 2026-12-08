# ADR 0010 — TypeScript contract types are generated from Rust

Status: accepted (2026-12-08)

## Context

About fifty types cross the boundary between the Rust backend and the
TypeScript frontend (workflow, definitions, diagnostics, reports, commands).
Hand-written TypeScript copies would be a second source of truth that fails
silently when a Rust field changes.

## Alternatives

1. Hand-written TypeScript interfaces.
2. `ts-rs`: derive macros that export a `.ts` file per type.
3. `specta` / `tauri-specta`: types plus typed command wrappers, generated
   from the Tauri command signatures.
4. A JSON Schema as the source, generating both sides.

## Decision

Option 2. Types in `ov-core`, `ov-engine` and `ov-session` derive
`ts_rs::TS` behind an optional `ts` feature, so the dependency is absent from
normal builds of the engine and SDK. Output goes to
`apps/desktop/src/lib/bindings`, is committed, and CI fails if regenerating
changes it. Identifier newtypes map to `string`; 64-bit counters map to
`number` (they are nanoseconds and revisions, far below 2^53).

Option 3 was not chosen because it ties the contract to Tauri: the types
would be generated from the desktop crate rather than from the crates that
own them, and a second frontend could not reuse the mechanism.

The twelve command names and their argument names are written by hand in one
file (`lib/backend/tauri.ts`) behind the `Backend` interface.

## Consequences

- A changed Rust type becomes a TypeScript compile error in the same change.
- `ts-rs` describes the *type*, not serde's omission rules: a field declared
  `Option<T>` and skipped when `None` is typed `T | null` although it can be
  absent. Frontend code treats `null` and `undefined` alike for such fields.
- Command names are not checked by the compiler. They are exercised by the
  end-to-end test. Tests on both sides share `edit-commands.json`, which the
  Rust side deserializes and the frontend tests compare emitted commands with.

## Open questions

- Generating the command wrappers as well, once a second frontend or a
  larger command surface justifies it.
