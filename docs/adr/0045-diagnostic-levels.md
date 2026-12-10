# ADR 0045: Diagnostic levels

Status: accepted (M6-H, 2026-12-10)

## Context

Vision tools produce diagnostic output besides their results: a find tool
returns a profile per caliper (centre line, projected and smoothed
values, gradient, candidates) so that a person can see why an edge was
or was not found. The compact-geometry gate (ADR 0039 amendment) measured
these profiles at about 30 % of a precision-measurement run and most of
its retained memory. A production run does not need them; an editor
does. Diagnostics must never change a result.

## Alternatives

1. **Separate nodes for diagnostics** (a "profile of caliper k" node):
   duplicates the work and the parameters.
2. **An input per node** ("produce profiles"): a setting in every
   workflow, saved with it, easily left on in production.
3. **A run-wide level** chosen by the host, with diagnostic outputs
   marked in the node metadata.

## Decision

Option 3.

- `ov_core::DiagnosticLevel` — `off`, `summary`, `full` (default `full`,
  so existing hosts and workflows behave as before).
- `OutputDefinition::diagnostic(level)` marks an output as filled only
  at that level or above; the catalog carries the mark (`diagnostic`).
- `ExecContext::diagnostics()` tells a node the run's level. Below an
  output's level the node sets it to its empty value (an empty list, an
  absent optional) and may skip the work behind it. **Results do not
  depend on the level.**
- `RunOptions::diagnostics` (engine), `RunRequest::diagnostics`
  (session), `ov run --diagnostics off|summary|full`, the MCP tools
  `run_workflow` and `benchmark_workflow` (`diagnostics`) set it. The
  engine passes it to every node, nested subgraphs included. The desktop
  editor runs at `full` and tags diagnostic outputs in the inspector.

First users: the find tools' `profiles` (`full`) and the example
extension's `example.contrast_map` `histogram` (`full`), which proves the
capability through the public SDK.

## Consequences

- Precision measurement at `off`: run 1.27 → 1.03 ms, retained values
  504 → 68 KiB, serialization 1.34 → 0.19 ms (geometry_gate, Windows,
  release); its 14 published outputs are identical at both levels.
- Tests: `the_diagnostic_level_of_a_run_reaches_every_node` (engine),
  `diagnostic_levels_change_only_the_profiles` (find tools: every other
  output equal at all levels), `the_histogram_is_filled_only_at_full_diagnostics`
  (example extension), a frontend test of the inspector projection.
- A workflow that connects a diagnostic output to a result-producing
  node makes that result depend on the level. The engine does not forbid
  it; the catalog mark lets editors and agents see it.

## Open questions

- A compile-time warning when a diagnostic output feeds a published
  output.
- Per-node levels (diagnostics only for the node being debugged).
- Which outputs of other tools are diagnostic (caliper regions at
  `summary`, intermediate images).
