# AI-native track: specification

Status per step in the [roadmap](../roadmap.md#ai-native-track). The full
architecture is [ai-native-architecture.md](../ai-native-architecture.md)
(ADR 0018); this page is the delivery contract.

## Requirement

People, programs and AI agents use the same backend. Every operation is an
`EditCommand` or a session/engine function with a headless test before it
has a UI; everything registered is described in the catalog; diagnostics and
errors have stable codes; the canonical workflow file is the source of
truth and model-oriented views are derived from it. No model provider in
the core, and nothing may require one.

## Steps

| Step | Delivers | Done when |
| --- | --- | --- |
| A0 | commands, revisions, atomic batches, described catalog, structured diagnostics | done with Milestone 2 |
| A1 — agent-ready services | element queries, dependencies, diagnostic data fields, examples and constraints in metadata, JSON Schemas, durable image references, test-suite commands, completion as a backend query, a headless driver outside Rust | each has a headless test and a machine-readable contract |
| A2 — MCP server and safety | `ov-mcp` adapter; permission classes, approval, isolated workspaces, previews, budgets, audit trail; compact form | partly delivered with Milestone 3 (patches, dry runs, budgets, compact projection, machine CLI); the adapter and permissions are open |
| A3 — embedded assistant | provider-neutral model interface with providers as extensions; proposal workflow in the desktop | a proposal is reviewed and applied as one undoable batch |
| A4 — agent evaluation | task format, harness scored by the engine, baseline agent, reference tasks | dataset measures need Milestone 8 |

## Obligations on every milestone

Spatial values (M4) and anything later must be readable through the catalog,
the machine CLI, the compact projection and patches like every other value;
new run-time failures carry stable codes.
