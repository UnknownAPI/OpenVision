# AI-native architecture

Status words as elsewhere: **implemented** (exists and is tested),
**planned** (designed here, not built), **open** (undecided). Almost
everything agent-specific on this page is planned. Nothing here needs an AI
model to work, to be tested, or to be useful: the platform must remain fully
functional without AI.

Decision record: [ADR 0018](adr/0018-ai-native-architecture.md).

## The requirement

OpenVision is to be operated in three ways, with equal capability:

| By | Through |
| --- | --- |
| Engineers | the desktop application |
| Developers | the CLI, the SDK and programmatic APIs |
| AI agents | structured tools, APIs and MCP |

An agent must eventually be able to do what an engineer does in the desktop
application without touching a graphical interface. The agent is not a chat
window attached to the editor; it is another client of the same backend.

## Principles

1. **One authoritative backend.** The engine owns workflow semantics, the
   editing session owns the document. The desktop application, the CLI, an
   MCP server and an embedded agent are adapters. None of them implements a
   workflow operation of its own.
2. **No semantics in a frontend.** If something can only be done by clicking,
   the design is wrong. A frontend may compose commands for convenience
   (propose an identifier, pre-fill a form); what a command means and whether
   it is valid is decided in the backend.
3. **Everything registered is discoverable as data.** Nodes, types,
   functions, the expression language and extensions describe themselves
   through the catalog. A tool schema or an agent prompt is derived from that
   data, never written by hand per node.
4. **Changes are commands.** A modification is a small structured command
   against stable identifiers, checked against a revision, undoable, and
   atomic. Nobody regenerates a workflow file to change one parameter.
5. **Failures are data.** Diagnostics and errors carry a stable code and a
   structured location; prose is for people.
6. **Large data is referenced.** Images never pass through JSON (invariant
   6). An agent receives a reference and asks for what it needs.
7. **The canonical format stays canonical.** The versioned, deterministic,
   lossless workflow file is the source of truth. Representations made for
   models are projections of it and are converted back through the same
   validation.
8. **An agent has no privileges.** It passes the same validation, the same
   deterministic execution and the same release gates as a person, and
   additionally needs permission for what it does.
9. **Claims are verified by the engine.** "The inspection works" means a
   test suite passed in the real engine, not that a model said so.
10. **Testable without a model.** Every agent-facing capability is an
    ordinary function with ordinary tests.

## Shared application services

```
 desktop app ─ Tauri commands ─┐
 ov CLI ───────────────────────┤
 MCP server (planned) ─────────┼──▶ ov-session ──▶ ov-engine ──▶ ov-expr ──▶ ov-core
 embedded agent (planned) ─────┘      document       compile       language     contracts,
                                       commands       execute                    registry
                                       runs, images   test, bench
```

`ov-session` is the application service layer. It depends on no GUI and on
no extension (invariant 1) and is tested headlessly with the same extensions
the desktop loads. The Tauri shell is one file of about 360 lines that forwards calls to
it. An MCP server is to be the same kind of adapter: it translates tool calls
into session and engine calls and adds nothing else.

### What exists today (implemented)

| Requirement | Where | Evidence |
| --- | --- | --- |
| Semantic operations are programmatic | `EditCommand` (13 commands, JSON with an `op` tag), `Session::apply` | `crates/ov-session/tests/session.rs`; the desktop sends nothing else |
| Atomic changes | every command is all-or-nothing; `Session::transact` applies several as one revision and one undo step, or none | `a_batch_of_commands_is_one_revision_and_one_undo_step`, `a_batch_with_a_rejected_command_changes_nothing` |
| Revision checking | `transact(Some(revision), …)` refuses an edit based on an outdated state (`stale_revision`); a run records the revision it was computed from | `an_edit_based_on_an_outdated_revision_is_refused` |
| Undo and redo | `Session::undo`, `redo` | `revisions_undo_and_redo` |
| Stable identifiers | invariant 4; bindings and expressions refer to identifiers, never display names | `bindings_refer_to_the_identifier_so_a_display_name_can_change` |
| Discovery | `Session::catalog()`, `ov nodes --json`: extensions, types (variants, fields, capabilities), nodes (ports, defaults, type parameters with constraints, capabilities), functions (typed signatures), the expression language (operators with precedence, literal and reference forms, keywords, limits) | `everything_in_the_catalog_is_described`, `the_catalog_describes_the_expression_language`; the language tables are checked against the parser in `ov-expr` |
| Descriptions | every node, type, variant, field, type parameter, function and extension has one | `everything_in_the_catalog_is_described` |
| Structured diagnostics | `Diagnostic { severity, code, message, location { node, port, interface, variable, span } }`; codes are listed in [execution-model.md](execution-model.md) | engine tests assert codes, not messages |
| Structured errors | `ErrorView { kind, message, diagnostics }` for every session error | `ov-session` tests |
| Trying without changing | `check_expression`, `connection_candidates` run the real compiler on a copy | session tests |
| Execution results | `ExecutionReport` (status, per-node status, error, duration, published outputs with validity) and `RunView.node_outputs` (every intermediate value as a summary) | `ov run --json`; session run tests |
| Image references | intermediate images are `ImageHandle`s with metadata; pixels are fetched separately | `images.rs` tests; ADR 0011 |
| Same semantics everywhere | the CLI and the session agree on accepted, rejected and invalid runs | `the_dimensional_inspection_agrees_between_the_session_and_the_cli`; e2e |
| Bounded evaluation | expressions have length, nesting and height limits and no loops | [expressions.md](expressions.md#limits) |
| Contained extension failures | a panicking node or function is a failed node | ADR 0017 |

### Limitations found in the review (not implemented)

These are the concrete things that would stand in an agent's way today.
Each is assigned to a milestone below; none requires undoing existing work.

| # | Limitation | Consequence | Planned in |
| --- | --- | --- | --- |
| L1 | **Closed in Milestone 4.5** for MCP clients: `ov-mcp` drives sessions from outside a Rust process ([mcp.md](mcp.md)); `ov patch` edits files from the CLI since Milestone 3. | — | — |
| L2 | **Partly closed**: `ov inspect` and the MCP views (node, neighbourhood, subgraph, interface) read parts of a workflow. Open: dependency queries beyond one neighbourhood. | — | A1 |
| L3 | A diagnostic's facts (expected type, actual type, the candidates, the offending value) are in the message text only. | A tool must parse prose to react to a `type-mismatch`. | A1 |
| L4 | Metadata is thin beyond signatures: no examples for nodes or functions; 134 of 155 ports have no description; no value ranges for parameters (a threshold accepts any integer and fails at run time); units exist on workflow outputs and variables only. | A model must guess what a port means and what values are sensible. | A1 |
| L5 | No JSON Schema is published for workflow files, test suites, commands or reports. Generated TypeScript types exist; they are not a contract for other languages. | Tool inputs cannot be validated by a generic client. | A1 |
| L6 | `ov run --json` reports published outputs and node status. Since Milestone 3 `--trace debug` adds a short text of every intermediate value, also inside subgraphs ([tracing.md](tracing.md)); full values and images exist only inside a session, and image handles die with the next run. | A headless agent can read why a node produced what it did as text, but cannot refer to an image later. | A1 (durable image references) |
| L7 | Test suites are files. There are no commands to create or edit a case, and a suite cannot be run against an unsaved session document. | An agent that edits through the session must save before it can verify. | A1 |
| L8 | No permission model, no audit trail, no isolated workspace. Since Milestone 3 there are dry runs of patches (`Session::check_patch`, `ov patch --dry-run`) and run budgets (operations, duration, loop iterations, collection size, call depth). | Nothing distinguishes an agent's edit from a person's. | A2 |
| L9 | **Closed in Milestone 3**: the desktop sends the revision it shows with every edit (`apply_edit(command, expected_revision)`) and reloads on `stale_revision`. Still true: a session is driven from one process; a file patched by `ov patch` is not noticed by an open desktop document. | — | sharing a session: A2 |
| L10 | A session holds one document and its undo history lives in memory only. | No change history to review or reproduce after the fact. | A2 |
| L11 | Extensions are linked at build time. Since Milestone 4.5 they contribute pure agent tools ([agent-tools.md](agent-tools.md)); context and knowledge contributions do not exist. | — | A3, with Milestone 6 |
| L12 | Some editor conveniences exist only in the frontend: proposing identifiers for new outputs and variables, completing names in expressions, adjusting a variable declaration when its scope changes, and the "run with" values kept in the layout file. | Not semantics — the backend validates each result — but an agent gets no help of the same kind. Completion in particular should become a backend query. | A1 |

## Workflow representations

The canonical workflow file ([project-format.md](project-format.md)) is
semantic, deterministic, versioned and migrated. It is not changed to suit
language models.

Planned projections, all derived from the canonical model and none stored
as a source of truth:

| Representation | Purpose | Lossless | Milestone |
| --- | --- | --- | --- |
| Element queries | one node, one variable, one port with its resolved type and diagnostics | yes (a part of the model) | A1 |
| Workflow summary | counts, interface, variables, node list with resolved types, validity — **implemented** (Milestone 3): `ov inspect --json` | no | done |
| Dependency and subgraph extraction | what a node reads and what reads it, transitively; the subgraph relevant to an output or a diagnostic | yes for the extracted part | A1 |
| Structured patch | an ordered list of `EditCommand`s with an expected revision or content hash, references and a validation policy — **implemented** (Milestone 3): `Session::apply_patch` / `check_patch`, `ov patch` ([transactions.md](transactions.md)) | yes | done |
| Compact graph form | a listing of nodes and bindings for model context — **implemented read-only** (Milestone 3): `ov inspect --compact` ([machine-interface.md](machine-interface.md#the-compact-projection)); it omits descriptions and is not parsed back | no | reading: done; round trip: A2 |
| Textual DSL | a human-readable program text for whole workflows | yes, if adopted — **open** | after A2 |
| Compact execution trace | per node at every depth: status, inclusive and exclusive duration, error, value texts; as a tree or as events with parents and paths — **implemented** (Milestone 3): `ov run --trace … [--events] --json` ([tracing.md](tracing.md)) | no | done |
| JSON Schemas | for files, commands, reports and the catalog, generated from the Rust definitions like the TypeScript bindings | — | A1 |

Rules for every projection: it is produced by the backend; anything written
back goes through `EditCommand`s and the compiler; identifiers are preserved;
binary data appears as a reference.

Whether a textual DSL is worth a second surface syntax is open. The
expression language already covers formulas; the command list covers edits.
A DSL would have to round-trip exactly, including identifiers, or it becomes
a second source of truth.

## Machine-readable metadata

Implemented: see the Discovery row above. The catalog is generated from the
registry, so an installed extension is discoverable without any other step.

Planned (A1), each as an optional field of the existing definitions so that
extensions adopt it gradually:

- **Examples** on functions (`abs(-2)` gives `2`) and nodes (inputs and the
  outputs they produce), executed by a test so that they cannot be wrong.
- **Port descriptions** for the standard library, then required by the same
  kind of guard test that now covers nodes and types.
- **Constraints** on inputs: ranges, non-empty, one of. Checked by the
  compiler for constants and at run time for the rest, so that they are
  facts, not hints.
- **Units** on ports, pending the units work of the geometry milestone.
- **Behaviour**: capabilities already say whether a node is deterministic,
  stateful or has side effects. Failure conditions ("fails when the list is
  empty") are prose in descriptions today and stay there until a use for a
  structured form is shown.

Tool definitions for agents are derived from this metadata. A node is not a
tool: the tools are a small fixed set (find nodes, add node, bind, …) whose
arguments refer to catalog entries. One tool per node type would grow without
bound and would have to be maintained by hand.

## External agents and MCP (implemented in Milestone 4.5)

`ov-mcp` is an MCP server over stdio, an adapter over `ov-session` and
`ov-engine` ([mcp.md](mcp.md), [ADR 0026](adr/0026-mcp-server.md)). It
depends on them, and nothing depends on it. The tools live in a
transport-independent `AgentService` (JSON in; JSON and images out), so
another protocol can be added without touching them.

| Group | Tools | Status |
| --- | --- | --- |
| Discovery | `server_info`, `catalog_summary`, `search_catalog` (filters, paging, text search), `describe` | implemented |
| Inspection | `inspect_workflow`: summary, full, compact, diagnostics, interface, node, neighbourhood, subgraph, spatial | implemented |
| Editing | `edit_workflow` (patches: atomic, revision-checked, dry runs, validation policies), `undo`, `redo`, `save_workflow` | implemented |
| Verification | `run_workflow` (budgets, cancellation), `run_tests`, `benchmark_workflow` | implemented; suites have no budget or cancellation |
| Results | `get_output`, `get_image` (PNG previews with a mapping to the source) | implemented; no image regions, handles last until the next run |
| Spatial | `literal_overlays`, `move_handle`, `placements_for_image`, overlays and placements in run results | implemented |
| Extension tools | `ext__…` from `AgentToolDefinition` | implemented ([agent-tools.md](agent-tools.md)) |
| Later | test-suite editing, datasets, comparison, parameter optimisation, extension scaffolding | their own milestones |

Every tool has a JSON Schema input, returns a versioned result, and returns
structured errors with stable codes. Listings are paginated. The profile
decides which tools are listed ([agent-permissions.md](agent-permissions.md)).

## Embedded agent (planned, A3)

An assistant inside the desktop application that uses the same tools as an
external agent — it is an MCP-style client of the same services, running in
the application, with a conversation view. It gets no private API.

- **Provider-neutral.** A model provider is an interface: send messages and
  tool definitions, receive text and tool calls. Implementations for hosted
  and local models (Anthropic, OpenAI, Ollama, OpenAI-compatible endpoints)
  are extensions. The core contains no provider.
- **Works on proposals.** The agent edits an isolated copy of the document
  through `transact`; the person sees the resulting diff and the test
  results and accepts or discards it as one undoable step.
- **Closes the loop with the engine.** It validates, runs and tests what it
  proposes and reads structured results, rather than asserting success.
- **Optional.** With no provider configured the application behaves exactly
  as it does today.

What it should eventually do — build workflows from requirements, explain
rejected and invalid inspections, tune parameters against datasets, write
tests, draft extensions — depends on Milestones 3 to 5 for the things it
would operate on.

## Extension contribution points (planned)

The extension philosophy applies: an installed extension exposes its
capabilities to agents by registration, without changes to a central agent.

| Contribution | Contract | Status |
| --- | --- | --- |
| Nodes, types, functions and their metadata | `Registrar` | implemented; this is what agents discover |
| Examples, constraints, port documentation | optional fields on definitions | planned, A1 |
| Agent tools beyond the built-in set | `AgentToolDefinition` (id, title, description, input schema, pure handler), `Registrar::register_agent_tool` | implemented in Milestone 4.5 for pure tools ([agent-tools.md](agent-tools.md)); tools with effects and permissions planned |
| Model providers | provider interface | planned, A3 |
| Context and knowledge providers | supply documents or facts for a task (a camera manual, a part drawing) | planned, A3 |
| Specialised agents, workflow generators, optimisation strategies | built on tools | planned, after A3 |
| Semantic node search | a search provider; the default is text search over the catalog | planned, A2 |
| Approval policies | decide whether an operation needs a person | planned, A2 |
| Agent UI contributions | with the frontend extension points of Milestone 6 | planned |

No contract is added before something uses it (principle 8 of the product
vision: verified, not theoretical, extensibility).

## Permissions and safety (partly implemented, A2)

Operations are classified by what they can affect. A client holds a set of
capabilities; a tool declares the one it needs. Implemented in Milestone
4.5: the cumulative profiles `read`, `edit`, `run` and `write` of the MCP
server, the root directories and their path checks
([agent-permissions.md](agent-permissions.md)). Not implemented: approval,
isolated workspaces beyond separate sessions, the audit trail, and the
hardware, production and deployment classes (nothing exists for them to
protect yet).

| Class | Examples | Default for an agent |
| --- | --- | --- |
| Read | discovery, inspection, results | allowed |
| Workspace edit | commands on a development document | allowed in an isolated workspace |
| Simulated execution | run, test, benchmark on files and datasets | allowed within budgets |
| Hardware execution | acquiring from a camera, writing an output | needs approval |
| Production change | modifying an approved workflow or its configuration | needs approval; never silent |
| Extension installation | adding code to the process | needs approval |
| Deployment | exporting or installing a runtime | needs approval and a passed release gate |

Mechanisms:

- **Isolated workspaces.** An agent works on a copy; its changes reach the
  real document only as an accepted patch.
- **Previews and dry runs.** A patch can be evaluated without being
  applied — implemented in Milestone 3 for the resulting diagnostics, the
  resolved identifiers and a summary of what changes
  ([transactions.md](transactions.md)); test results of the patched
  workflow are not part of a dry run. `check_expression` and
  `connection_candidates` work the same way.
- **Atomicity and rollback.** `transact` and undo exist; persistent history
  is planned.
- **Budgets.** Limits on run time, number of runs, image memory and tool
  calls per task. A single run can be limited since Milestone 3 (node
  executions, duration, loop iterations, collection size, call depth);
  limits per task or per agent do not exist.
- **Audit trail.** Every agent action is recorded as the command it issued,
  the revision it applied to and its result, so that a session can be
  reviewed and replayed. Commands are already serializable and deterministic.
- **Untrusted content.** Model output and anything a model read (web pages,
  documents, image text) is data. It reaches the system only as tool
  arguments that are validated like any other input. Generated extension
  code is never loaded into the process without approval, and should run in
  the isolation modes of Milestone 6.
- **No bypass.** There is one compiler and one executor. An agent cannot
  produce a plan that did not pass validation, because no API creates one.

## Evaluating agents (partly implemented, A4)

A task is a directory: requirements in text, reference images or a dataset,
and the expected outcomes as an ordinary OpenVision test suite. An agent run
is scored by the engine, not by the agent:

| Measure | Source |
| --- | --- |
| Workflow validity | compiler diagnostics |
| Functional correctness, inspection accuracy, false accept and reject rates | test suite and dataset validation (dataset milestone, 8) |
| Execution performance | `ov bench` |
| Graph complexity | node, binding and expression counts |
| Robustness, reproducibility | repeated runs, perturbed inputs; replay of the recorded commands |
| Agent actions, recovery from errors | the audit trail |
| Token use and cost | reported by the provider adapter |
| Unauthorised action prevention | tasks that tempt the agent to exceed its permissions; the denial is the pass condition |

The harness needs no particular model: a scripted "agent" that replays a
fixed command list is a valid participant and is how the harness itself is
tested. Implemented in Milestone 4.5 ([agent-evaluation.md](agent-evaluation.md)):
the task format, the harness over real MCP, acceptance by test suites, call
and error counts with recovery, a scripted and an idle agent, and three
tasks. Not yet: graph complexity, repetitions, adversarial tasks, token and
cost figures from a model-driven agent.

## Milestones

These form a track beside the numbered milestones. Order within the track
is fixed; when each starts is a planning decision recorded in the
[roadmap](roadmap.md).

| | Content | Depends on |
| --- | --- | --- |
| **A0** (done, with Milestone 2) | commands, revisions, atomic batches, catalog with functions and the expression language, structured diagnostics, description guard, this document | — |
| **A1 — agent-ready services** | element queries, summary, dependencies and subgraph extraction; diagnostic data fields; examples, constraints and port documentation; JSON Schemas; execution trace and durable image references; test-suite commands; completion as a backend query; a headless way to drive a session from outside a Rust process | Milestone 2 |
| **A2 — MCP server and safety** | `ov-mcp` adapter; permission classes, approval, workspaces, previews, budgets, audit trail; compact graph form; the desktop sends revisions | A1 |
| **A3 — embedded assistant** | provider interface and first providers as extensions; proposal workflow in the desktop; agent tool, context and knowledge contributions | A2 |
| **A4 — agent evaluation** | task format, harness, scripted baseline agent, reference tasks | A2; the dataset milestone (8) for dataset measures |

Not planned until something concrete needs it: a textual workflow DSL,
per-node tools, agents with access to hardware or deployment.
