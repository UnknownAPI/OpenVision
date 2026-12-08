# ADR 0018 — AI agents are clients of the shared services

Status: accepted (after Milestone 2).

## Context

OpenVision is to be operable by engineers through the desktop application,
by developers through the CLI and SDK, and by AI agents through structured
tools and MCP, with equal capability. The requirement arrived when
Milestone 2 was complete. The question was what it changes now, and what it
only adds later.

The existing architecture already separates an engine that owns semantics
(invariant 3), an editing session without GUI dependencies that applies
serializable commands (ADR 0008), and frontends that keep no workflow model.
The desktop application is therefore already "a client of structured
tools"; an agent needs the same thing a frontend needs.

## Alternatives

1. **An assistant inside the desktop application** that manipulates the
   frontend or has its own shortcuts into the backend. Fast to demonstrate.
   It creates a second, untested path to every operation, cannot be used
   headlessly, and ties the product to one model provider's interface.
2. **A model-friendly workflow format as the primary format.** Easier for a
   model to write; gives up determinism, migration and the single source of
   truth for a property (token efficiency) that a projection can provide.
3. **Agents as one more adapter over `ov-session` and `ov-engine`**, with
   model-oriented representations as projections of the canonical model and
   safety enforced in the services, not in the agent.

## Decision

Alternative 3.

- `ov-session` is the application service layer for every client. An MCP
  server and an embedded agent are adapters like the Tauri shell. They may
  not implement workflow operations themselves.
- The canonical workflow format is unchanged and remains the source of
  truth. Compact forms, summaries, partial views and any future textual DSL
  are derived from it and written back only through `EditCommand`s and the
  compiler.
- Agent tools are a small fixed set parameterised by catalog entries. Tool
  schemas and discovery are derived from registered metadata; there is no
  per-node tool definition.
- Permissions, approval, budgets and audit are properties of the services.
  An agent cannot obtain an executable plan that did not pass validation.
- No model provider is part of the core. The platform works without AI.
- Every agent-facing capability is testable without a model.

Three gaps were closed immediately because they were small and each was a
plain inconsistency with the above:

- `Session::transact` applies several commands atomically as one revision
  and one undo step, and can check an expected revision (`stale_revision`).
- The catalog describes the expression language itself (operators with
  precedence, literal and reference forms, keywords, limits). The tables
  live in `ov-expr` and are tested against the parser.
- A test requires a description on every node, type, variant, field, type
  parameter, function and extension that the applications load.

Everything else is planned in
[ai-native-architecture.md](../ai-native-architecture.md), which also lists
the limitations the review found (L1–L12).

## Consequences

- New behaviour belongs in `ov-engine` or `ov-session` first, with a
  headless test; a frontend feature that has no backend operation behind it
  is a defect (CLAUDE.md, invariant 10).
- Metadata quality becomes part of the SDK contract: a registered item
  without a description fails the build's tests.
- The language tables in `ov-expr` must be updated with the parser. The
  tests catch a wrong example or a changed binding order; they cannot catch
  a new operator that nobody listed.
- `ov-expr` now depends on serde (and optionally ts-rs) for those tables.
- The desktop application does not yet send a revision with its edits. That
  is correct for one client per session and must change before an agent
  shares a session with a person (L9).

## Open questions

- How a process that is not Rust drives a session before the MCP server
  exists: a `ov` subcommand speaking JSON lines, or nothing until A2.
- Whether a textual DSL is worth a second surface syntax.
- Whether diagnostics get a typed `data` field per code or a generic map.
- Where the audit trail is stored and whether undo history becomes
  persistent with it.
- How a constraint on an input (a range) is expressed so that the compiler
  and the node agree on it.
