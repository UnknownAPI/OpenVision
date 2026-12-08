# ADR 0004 — Workflow file format

Status: accepted (2026-12-08)

## Context

Workflows must be human-readable, diffable, versioned, deterministic to
write, and free of editor state.

## Alternatives

1. TOML — pleasant for flat configuration, awkward for nested bindings.
2. YAML — readable, but ambiguous scalars and a large parser surface.
3. JSON — verbose, but unambiguous, universally tooled, native to the
   future web frontend.
4. A custom text DSL.

## Decision

JSON, extension `.ovflow.json`, with `format` and `format_version` fields.
Nodes, inputs and outputs are objects keyed by identifier and written in
sorted order with fixed indentation and a trailing newline. Unknown fields
are rejected. Unsupported versions are refused with a specific error. Editor
layout goes in a sidecar file.

## Consequences

- Stable diffs; a node move never touches the workflow file.
- No comments in files; `description` fields serve instead.
- Duplicate JSON keys are resolved by the parser (last one wins) rather than
  reported.
- Integers and floats are distinguished by the presence of a fraction
  (`1` vs `1.0`).

## Open questions

- Format of the project manifest (TOML proposed).
- Whether to reject duplicate keys with a custom deserializer.
