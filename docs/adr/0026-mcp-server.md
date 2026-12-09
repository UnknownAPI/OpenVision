# ADR 0026 — The MCP server, agent tools and permissions

Status: accepted (milestone 4.5).

## Context

Milestone 4.5 makes OpenVision usable by external AI agents through the
Model Context Protocol ([specification](../specifications/m4.5-agent-access.md),
part 3). The constraints:

- **Invariant 10.** People, programs and agents use the same backend. Every
  change is an `EditCommand`, and no model provider is part of the core.
- **Invariant 3.** The engine owns workflow semantics. A second frontend must
  not grow its own validation.
- **No GUI dependency.** The server must run with no Tauri, GUI, network or
  model.
- **Extensions.** They must be able to contribute agent tools without
  server-specific code, with `ov-core` as their only dependency.
- **Safety.** An agent must not reach outside what it was given, and
  untrusted text stays data.

What already existed:

- the editing session with revision-checked transactions, patches and dry
  runs (ADR 0020);
- the compact projection and `inspect` (ADR 0018);
- run budgets and cancellation;
- image handles and the preview encoding (ADR 0011);
- overlays and placements (ADR 0025).

## Alternatives

**MCP library.** Options considered:

- writing the protocol by hand: JSON-RPC over stdio is small, but the
  protocol's versions, capabilities and cancellation are not;
- community crates;
- the official Rust SDK `rmcp`, maintained in the `modelcontextprotocol`
  organisation, Apache-2.0, supporting protocol versions up to 2026-07-28.

Chosen: `rmcp` 3.12, with default features off and only `server` and
`transport-io`. The client features are a development dependency.

**Where the tools live.**
- (a) Tool handlers inside the `rmcp` handler.
- (b) A transport-independent `AgentService` (JSON in, JSON and images out)
  with a thin MCP adapter.
- (c) Tools as Tauri commands, reached through the desktop.

(c) needs a GUI. (a) ties every test to the protocol. Chosen: (b). The
service is tested directly, and the adapter is tested over real stdio.

**How agents edit.**
- (a) One tool per edit command or node type.
- (b) One tool taking a patch: the existing commands, with transaction-local
  references, a validation policy, an expected revision and dry runs.

(a) grows with the catalog and duplicates the command set. Chosen: (b). A
new node needs no change to the server, and atomicity and rollback are the
session's.

**Permissions.**
- (a) A capability list per tool and per client.
- (b) Cumulative profiles (`read` < `edit` < `run` < `write`) fixed at start.

Over stdio there is one client: whoever started the process. Chosen: (b),
with roots for paths. Finer classes (hardware, production, deployment) are
added when something exists to protect.

**Extension tools.**
- (a) Tools with access to the session or to resources.
- (b) Pure functions from JSON to JSON, with a declared input schema.

(a) would let extension code change workflows outside the commands and
needs a permission model for extension effects. Chosen: (b). A tool that
wants a change returns it for the agent to apply with `edit_workflow`.

**Images.**
- (a) Full-resolution base64 in JSON.
- (b) Sized PNG previews as MCP image content, with an explicit mapping.

Invariant 6 rules out (a). Chosen: (b). The PNG encoder is a few dozen
lines (stored deflate) rather than a new dependency.

**Desktop coordination.**
- (a) Live shared sessions between the desktop and agents.
- (b) Isolated sessions coordinated through files, protected by the
  existing external-modification check.

(a) is a larger design (who owns undo, how the desktop shows foreign
edits). Chosen: (b), documented as the supported mode.

## Decision

- **Crate.** A crate `ov-mcp` (library and binary) depends on `ov-core`,
  `ov-engine`, `ov-session`, the standard library and the example
  extension. Nothing depends on it. The binary serves MCP over stdio, logs
  to stderr, and reads no environment variables.
- **Results and errors.** Every tool result carries `schema`
  (`openvision.mcp.<tool>`) and `schema_version` (1). A failure is a tool
  result with `isError` and a structured error with a stable `code`. Session,
  patch and placement codes pass through unchanged.
- **Editing.** `edit_workflow` takes a patch's operations. A change requires
  `expected_revision`, and `dry_run` goes through `Session::check_patch`.
- **Runs.** They take inputs, variables and a budget capped by the server's
  maximum (`RunRequest`, added to `ov-session`). The MCP request's
  cancellation token cancels the run. Runs get the same resources as `ov run`
  and the desktop.
- **Previews.** `get_image` returns a PNG and its mapping: step,
  source/preview size, frame, origin, and the pixel-centre convention.
- **Agent tools.** `ov_core::AgentToolDefinition` defines them:
  - id, title, description, a JSON Schema object for input, and a pure
    handler;
  - registered with `Registrar::register_agent_tool`;
  - called through `catch_unwind`, with results capped at 1 MiB.
  
  The catalog lists them. MCP names them `ext__<id with . as __>`, and they
  need `read`. The example extension contributes `example.annulus.describe`.
- **Permissions.** Profiles and roots are as described in
  [agent-permissions.md](../agent-permissions.md). Paths are canonicalised
  before the root check, and a suite's workflow is checked too.
- **Demonstration and evaluation.** `examples/agent_demo` and
  `examples/agent_eval` are clients of the binary over real MCP. Tasks in
  `evaluation/tasks` are scored by their acceptance suites through the
  engine.

## Consequences

- **One backend.** Agents, the CLI and the desktop share one backend. The
  demonstration checks that `ov run` gives the same outputs as the MCP run
  of the saved workflow.
- **No per-node work.** New nodes, types and functions appear in the server
  without changes, and so do agent tools of linked extensions.
- **One call at a time.** The service is behind one mutex, so a long run
  delays other calls on the same connection. Cancellation is the remedy.
- **Unrestricted node file access.** Files that nodes open while a workflow
  runs are not restricted by the roots, and extensions run unsandboxed in the
  process. Both are documented, not solved.
- **Extensions are compiled in.** `ov_mcp::registry()` lists them, as the
  desktop does. Dynamic loading waits for Milestone 6.
- **Example journal.** `ov-mcp` depends on the example extension for its
  journal resource, as `ov run` and the desktop do. A host with real
  resources will provide its own.

## Open questions

- An HTTP transport, and with it authentication and per-client profiles.
- Progress notifications during runs and test suites; budgets and
  cancellation for test suites.
- Durable image references across runs (L6), image regions, and rendered
  annotated previews.
- Agent tools with effects: their resources, a permission class above
  `read`, versions and output schemas.
- Whether MCP names of agent tools should be checked for collisions at
  registration.
- Live shared sessions between the desktop and agents (A2).
