# Architecture

Status words used across the docs: **implemented**, **planned** (designed
for, not built), **open** (undecided).

## Crates

```
                 ┌──────────────┐
                 │   ov-core    │  SDK: ids, types, values, images,
                 │              │  node contracts, registry, diagnostics
                 └──────▲───────┘
        ┌───────────────┼────────────────────┐
┌───────┴──────┐ ┌──────┴───────┐ ┌──────────┴─────────┐
│  ov-engine   │ │    ov-std    │ │   ov-ext-example   │
│ workflow,    │ │ standard     │ │ third-party-style  │
│ compile,     │ │ node library │ │ extension          │
│ execute,     │ │ (extension)  │ │ (examples/)        │
│ test, bench  │ └──────▲───────┘ └──────────▲─────────┘
└───────▲──────┘        │                    │
        └───────────────┼────────────────────┘
                 ┌──────┴───────┐
                 │    ov-cli    │  composition root: builds the registry,
                 │  (`ov` bin)  │  drives the engine
                 └──────────────┘
```

| Crate | Responsibility | May depend on |
| --- | --- | --- |
| `ov-core` | Public SDK contracts. No workflow or scheduling logic. | external crates only |
| `ov-engine` | Workflow document, compiler, executor, test and bench harness. | `ov-core` |
| `ov-std` | Standard nodes, as an ordinary extension. | `ov-core` |
| `examples/extensions/*` | Example third-party extensions. | `ov-core` |
| `ov-cli` | Headless CLI. | everything above |
| desktop app (planned) | Tauri shell + Svelte UI. Same role as the CLI. | everything above |

The engine never depends on an extension; an extension never depends on the
engine. Only *applications* (composition roots) name concrete extensions.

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

## How the frontend will fit (planned)

The Tauri backend will hold the `Registry` and the authoritative `Workflow`.
The UI fetches node definitions (the same data as `ov nodes --json`), renders
nodes generically from them, sends edit commands, and receives diagnostics and
`ExecutionReport`s. Image previews use a dedicated binary channel keyed by
handle, never JSON. Editor layout is stored in a sidecar file, not in the
workflow ([project-format.md](project-format.md)).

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
| Port types are plain ids — no generics yet | Needed for lists/optionals and generic nodes; design in milestone 2. **Open.** |
| Sequential executor only | Plan records explicit dependencies; parallel scheduling can be added without changing node contracts (`Node: Send`). |
| A panicking node takes down the host | Not caught today. Isolation modes are the real answer; whether to add in-process `catch_unwind` is **open**. |
| JSON vs. TOML for project files | JSON for workflows (ADR 0004); project manifest format **open**. |
| Svelte Flow compatibility with Svelte 5 | Verify at the start of the desktop increment. |
| Workflow-input type check is exact at run time | Callers must supply the declared type; the CLI and test harness coerce for them. Revisit with the Tauri API. |
