# ADR 0006 — In-process extension registration first

Status: accepted (2026-12-08)

## Context

Extensibility is the top requirement, eventually through static linking,
native plugins over a C ABI, WebAssembly, external processes, Python and
visual subgraphs. Implementing them all now would be speculative.

## Alternatives

1. Design the C ABI first and build everything, including built-ins, on it.
2. Start with Rust traits in-process, shaped so that other modes can be
   added as adapters.

## Decision

Option 2. An `Extension` registers types, conversions and nodes with a
`Registrar`. The `Registry` validates the whole extension against a staged
copy and commits atomically. Built-in types go through the same path.

Shaping for later modes:

- `NodeDefinition`, `TypeDefinition` and `ExtensionManifest` are plain
  serializable data without behaviour.
- Behaviour is behind two small traits (`NodeFactory`, `Node`).
- `ExecContext` exposes inputs and outputs by port id, not by generics.
- Manifests carry an SDK version that the registry checks.

## Consequences

- The contract is exercised today by three independent extensions (standard
  library, example extension, engine test extension).
- Rust trait objects are not a stable ABI; in-process extensions must be
  compiled with the host. Accepted for this stage.
- The first out-of-process adapter will test whether the data-only
  definitions are sufficient; expect SDK changes then.

## Open questions

- Permissions and dependencies in the manifest (added with enforcement).
- Whether extension ids must prefix the ids of what they register.
- Containment of panics in in-process extensions.
