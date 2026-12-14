# Architecture

Status words used across the docs: **implemented**, **planned** (designed
for, not built), **open** (undecided).

## Crates

```
                      ┌──────────────┐
                      │   ov-core    │  SDK: ids, types, values, images,
                      │              │  node contracts, registry, diagnostics
                      └──────▲───────┘
          ┌──────────────────┼─────────────────────┐
  ┌───────┴──────┐           │                     │
  │   ov-expr    │  expression language: parse, type-check, evaluate
  └───────▲──────┘           │                     │
  ┌───────┴──────┐    ┌──────┴───────┐   ┌─────────┴──────────┐
  │  ov-engine   │    │    ov-std    │   │   ov-ext-example   │
  │ workflow,    │    │ standard     │   │ third-party-style  │
  │ compile,     │    │ node library │   │ extension          │
  │ execute,     │    │ (extension)  │   │ (examples/)        │
  │ test, bench  │    └──────▲───────┘   └─────────▲──────────┘
  └──▲────────▲──┘           │                     │
     │   ┌────┴─────────┐    │                     │
     │   │  ov-session  │    │   editing session: commands, undo,
     │   │              │    │   layout, runs, image handles
     │   └────▲─────────┘    │                     │
  ┌──┴────────┼──────────────┴─────────────────────┴──┐
  │   ov-cli  │            ov-desktop                  │  composition roots:
  │ (`ov`)    │  (Tauri shell + Svelte frontend)       │  build the registry
  └───────────┴────────────────────────────────────────┘
```

| Crate | Responsibility | May depend on |
| --- | --- | --- |
| `ov-core` | Public SDK contracts. No workflow or scheduling logic. | external crates only |
| `ov-expr` | The expression language: parser, type checker and evaluator over `ov-core` types, values and registered functions. Knows nothing about workflows; names are resolved through a trait the engine implements. | `ov-core` |
| `ov-engine` | Workflow document, compiler, executor, test and bench harness. | `ov-core`, `ov-expr` |
| `ov-std` | Standard nodes, as an ordinary extension. | `ov-core` |
| `examples/extensions/*` | Example third-party extensions. | `ov-core` |
| `ov-session` | Editing session for interactive frontends: one open workflow, edit commands, undo, layout sidecar, runs, image handles. No GUI or Tauri types. | `ov-core`, `ov-engine` |
| `ov-metrics` | Metrics and statistics as pure functions over numbers. No images, files or datasets. | external crates only |
| `ov-data` | The dataset service: storage, versions, annotations, queries, import and export, quality, proposals, training data (ADR 0066, 0067). | `ov-core`, `ov-engine`, `ov-metrics` |
| `ov-eval` | The evaluation service: studies, comparisons, gates, measurement systems, reports, and the table of operations the CLI, MCP and the desktop use (ADR 0068). | `ov-data`, `ov-metrics`, `ov-engine`, `ov-session` |
| `ov-tasks` | One lifecycle for work that takes long: identity, status, places, records (ADR 0080). Knows no kind of work. | `ov-core`, `ov-data` |
| `ov-train` | Training through workers, experiments, models, choice of samples (ADR 0070 to 0072). | `ov-ai`, `ov-data`, `ov-eval`, `ov-engine`, `ov-tasks` |
| `ov-optimize` | Searches for better settings of a workflow; every trial is a study of `ov-eval` (ADR 0077). | `ov-data`, `ov-eval`, `ov-engine`, `ov-session`, `ov-tasks` |
| `ov-workbench` | Recordings, experiments, previews, projects, tasks and learning as one table of operations for the window, the CLI and MCP (ADR 0078, 0079). | `ov-data`, `ov-eval`, `ov-engine`, `ov-session`, `ov-tasks` |
| `ov-git` | Asks the installed git and reads its answers (ADR 0083). | none |
| `ov-learn` | What explains OpenVision in OpenVision (ADR 0082), an extension like any other. | `ov-core` |
| `ov-cli` | Headless CLI. `ov patch` edits a workflow file through an editing session. | everything above |
| `ov-desktop` (`apps/desktop/src-tauri`) | Tauri shell: one thin command per session operation, binary image channel. | `ov-core`, `ov-session`, extensions, Tauri |

The engine never depends on an extension; an extension never depends on the
engine. Only *applications* (composition roots) name concrete extensions.

`ov-desktop` is a workspace member but not a *default* member: plain
`cargo build`, `cargo test` and `cargo clippy` act on the headless crates and
need no GUI libraries. `--workspace` (or `-p ov-desktop`) includes the shell,
which also needs the built frontend (`pnpm build` in `apps/desktop`).

The conceptual subsystems from the product brief (Graph, Compiler, Executor,
Testing, Benchmarking, …) are modules of `ov-engine` today. They become crates
when a second consumer needs one without the others
([ADR 0001](adr/0001-workspace-structure.md)).

## Core versus extensions

In the core: *mechanisms* — identifiers, the value model, the image buffer,
the node/extension contracts, the registry, the workflow format, validation,
planning, execution, instrumentation.

In extensions: *content* — every node, every type beyond the five built-ins,
every conversion, and later devices, protocols and UI contributions. Even the
five built-in types are registered by `CoreExtension` through the public
`Registrar`; the engine has no list of known types or nodes.

## Data flow of a run

```
*.ovflow.json ──Workflow::load──▶ Workflow (editable, serializable)
                                     │ compile(&workflow, &registry)
                                     ▼
                     diagnostics + Plan (steps in dependency order,
                                     │   slots, factories, conversions)
                                     │ Executor::new(plan)   (node objects created)
                                     ▼
          inputs ──Executor::run──▶ ExecutionReport (status, published
                                     outputs with validity, per-node
                                     status / timing / error)
```

The `Workflow` is what users edit and what is saved. The `Plan` is derived,
never saved (yet), and owns everything needed to execute, so an executor
needs neither the registry nor the workflow. This is the seam where future
optimisation passes and the exported production runtime attach.

## How the frontend fits (implemented)

```
Svelte frontend ──invoke(command)──▶ ov-desktop ──▶ Session ──▶ ov-engine
   AppModel     ◀──DocumentState───              (ov-session)
   projectGraph ◀──RunView─────────
   ImageViewer  ──GET ovimage://localhost/<handle>[?region]──▶ binary overview / tiles
```

The session holds the `Registry` and the authoritative `Workflow`. The
frontend fetches the catalog (the same data as `ov nodes --json`), renders
nodes generically from it, sends edit commands and replaces its state with
the snapshot each one returns. Image pixels use a dedicated binary channel
keyed by handle, never JSON: an overview first, then tiles of the visible
area at the level of detail the zoom needs ([image-viewer.md](image-viewer.md),
ADR [0027](adr/0027-viewer-rendering.md)). Editor layout is stored in a sidecar file, not
in the workflow. TypeScript types for everything crossing the boundary are
generated from the Rust definitions.

Details: [editing-session.md](editing-session.md), [desktop.md](desktop.md),
ADRs [0008](adr/0008-editing-session.md)–[0012](adr/0012-frontend-architecture.md).

## Clients: people, programs and agents

The session is the application service layer for every client. The desktop
shell is one adapter; the CLI uses the engine and the session directly; an
MCP server and an embedded agent are planned as further adapters and may not
implement workflow operations of their own. What makes that possible is
already in place: every change is a serializable command applied atomically
against a revision, everything registered is discoverable as data (including
the expression language), and diagnostics and errors carry stable codes.
What is missing — element-level queries, richer metadata, schemas,
permissions, audit — is listed in
[ai-native-architecture.md](ai-native-architecture.md)
([ADR 0018](adr/0018-ai-native-architecture.md)).

## How future extension modes fit (planned)

All of them are adapters that produce what the registry already consumes —
`NodeDefinition`s (plain serializable data) and `NodeFactory`/`Node` objects:

- **Native plugins (C ABI):** a host-side adapter loads the library, reads
  definitions as serialized data and wraps exported functions in a `Node`.
  `ExecContext` is intentionally an id-based accessor API so it maps to a
  C function table. Rust trait objects never cross the boundary.
- **WebAssembly / external process:** the same adapter shape with a different
  transport; values are marshalled, images shared via handles.
- **Subgraphs as nodes:** a `Node` whose `execute` runs a nested plan.

## Risks being tracked

| Risk | Mitigation / status |
| --- | --- |
| `Value` enum growth vs. extensibility | `Custom` variant proven by test; geometry will show whether more built-ins are needed. |
| Structure types can only be defined by extensions | Users will want to define record types in a project without writing Rust. **Open.** |
| Sequential executor only | Plan records explicit dependencies; parallel scheduling can be added without changing node contracts (`Node: Send`). |
| A defective extension takes down the host | Panics in node execution and expression functions are caught and reported as failed nodes ([ADR 0017](adr/0017-panic-containment.md)). Aborts, endless loops and panics in other extension callbacks are not; isolation modes are the real answer. |
| JSON vs. TOML for project files | JSON for workflows (ADR 0004); project manifest format **open**. |
| Svelte Flow compatibility with Svelte 5 | Resolved: `@xyflow/svelte` 2 is built on Svelte 5 runes; used by the editor. |
| Whole-document snapshots after every edit | Simple and drift-free; cost grows with workflow size. Patches can be added behind the same commands (ADR 0008). Not measured on large graphs. |
| Frontend extension points are unproven | Registries exist; only value editors have a user. Run-time loading is **open** (ADR 0012). |
| Workflow-input type check is exact at run time | Callers must supply the declared type; the CLI and test harness coerce for them. The session coerces editor-supplied run inputs the same way. |
