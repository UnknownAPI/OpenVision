# ADR 0087: one tool layer for every agent, external or embedded

Status: proposed (M9.5, awaiting the owner's review of the specification)

## Context

The MCP server's 79 tools live in `AgentService` inside `ov-mcp`. The desktop calls
the same service crates through its own Tauri adapter. Argument parsing, JSON
Schemas, the mapping of operations to permissions, root confinement, budgets and
whether the author is an agent are each decided in one adapter
([m9.5 specification](../specifications/m9.5-integrated-ai-engineering-assistant.md),
section 2, G1 to G4). Some refusals of person-only decisions exist only in the MCP
adapter. An embedded assistant needs the same tools on the window's live documents.

## Alternatives

- **The assistant as an MCP client of an `ov-mcp` subprocess**: one implementation,
  but a second session per document, edits that meet the window's only through
  files, and every result serialized twice. The window and the assistant would see
  different revisions.
- **Tools written again in the desktop** (TypeScript or Tauri commands): a second
  implementation that drifts, and permissions enforced by the frontend.
- **Moving the tools into `ov-session`**: `ov-session` would depend on datasets,
  training, calibration and the workbench; invariant 1 keeps it small.

## Decision

- A crate `ov-agent` holds every agent tool: definition, input and output types,
  schema derived from the types (`schemars`), dispatch, permission, confinement,
  budgets, bounded results, error codes and the author (`agent: true`).
- It is generic over a `Host` that provides documents, calibration projects, the
  data and training desks, the workbench and tasks. `ov-mcp` provides a host with its
  own documents; the desktop provides one with the window's live documents.
- `ov-mcp` becomes a stdio adapter over `ov-agent` with unchanged tool names and
  results; its existing tests are the compatibility proof.
- Person-only rules live in the services, not in adapters: calibration approval,
  taking over and deleting experiments, Git commits and downloads gain an author
  check where they lack one.
- A tool added for the assistant is added to `ov-agent` and therefore to MCP.

## Consequences

- One place decides what an agent may do; a test can list every tool and its
  permission for every mode.
- The desktop gains a dependency on `ov-agent` (not on `ov-mcp`).
- The registry composition, now copied between `ov-mcp` and the desktop, moves into
  one function used by both.
- Schemas become stricter where they were untyped `object`s; clients that sent
  well-formed requests are unaffected.

## Open questions

- Whether the op families (`data_*`, `train_*`, …) stay one tool per family with a
  typed `request`, or become one tool per operation for the model's benefit. To be
  decided with the baseline benchmark's friction report.
