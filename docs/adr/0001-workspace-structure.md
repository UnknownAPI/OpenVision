# ADR 0001 — Workspace structure and dependency direction

Status: accepted (2026-12-08)

## Context

The product brief lists about fifteen conceptual subsystems. The engine must
run without a GUI, and built-in functionality must use the same contracts as
third-party extensions.

## Alternatives

1. One crate per conceptual subsystem from the start.
2. A single engine crate that also contains the standard nodes.
3. Few crates split along *dependency rules that must be enforced*.

## Decision

Option 3. Four crates plus examples: `ov-core` (SDK), `ov-engine`,
`ov-std`, `ov-cli`. Crate boundaries exist where the compiler should enforce
a rule: extensions cannot see the engine; the engine cannot see extensions;
nothing below the applications can see a GUI. Subsystems without such a rule
(graph, compiler, executor, testing, bench) are modules of `ov-engine`.

## Consequences

- "The engine does not special-case nodes" is enforced by the build: the
  engine cannot name a standard node.
- Splitting `ov-engine` later is mechanical (modules are already separate).
- The SDK and the internal core are the same crate, so every public item in
  `ov-core` is an SDK commitment. Keep it small.

## Open questions

- Whether a thin `ov-sdk` facade is needed once `ov-core` has items that
  extensions should not use.
