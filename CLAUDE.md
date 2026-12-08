# OpenVision — instructions for Claude Code sessions

Open-source industrial machine vision platform (Rust engine, future Tauri +
Svelte 5 desktop editor). Read `docs/architecture.md` and `docs/roadmap.md`
before starting work; the roadmap says what is implemented and what is next.

## Commands (run from the repository root)

```sh
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p ov-cli -- test examples/foreground-ratio/foreground_ratio.ovtest.json
```

All four must pass before a change is reported as done. Never report a
command as passing without having run it.

## Architectural invariants

1. Dependency direction: `ov-core` ← `ov-engine` ← applications (`ov-cli`,
   future desktop app). Extensions (`ov-std`, anything under
   `examples/extensions/`) depend on `ov-core` **only**. `ov-engine` must not
   depend on any extension, on Tauri, or on a GUI.
2. No node or type is special-cased in `ov-core` or `ov-engine`. Built-ins
   register through `Extension`/`Registrar` like third-party code. If the
   engine needs to know a node type id, the design is wrong.
3. The engine owns workflow semantics; frontends only edit and display.
4. Identifiers (`TypeId`, `NodeTypeId`, `PortId`, `NodeId`, `InterfaceId`) are
   stable and never derived from display names. Renaming one is a breaking
   change that needs a migration.
5. Workflow files are semantic only — no editor layout — and versioned via
   `format_version`. Changing the schema means bumping the version and adding
   a migration in `Workflow::from_json`.
6. Images never pass through JSON. `Value`'s `Serialize` emits metadata only.
7. Images are immutable and shared (`Arc`); nodes never mutate inputs.
8. Node `Capabilities` are binding: never add an optimisation that drops or
   reorders side-effecting nodes.
9. A rejected part (valid `false`) and an invalid inspection (failed run,
   `Validity::Invalid`) must stay distinguishable.

## Conventions

- `unsafe` is forbidden workspace-wide; `unwrap`/`expect` are denied by Clippy
  outside tests. Return structured errors (`thiserror`) instead.
- Deterministic output: use `BTreeMap`/`BTreeSet` for anything serialized or
  that affects execution order.
- New diagnostics get a stable kebab-case `code`; list it in
  `docs/execution-model.md`.
- Every new node gets unit tests; every new engine behaviour gets a test in
  `crates/ov-engine/tests/engine.rs` using only public APIs.
- Add dependencies sparingly; licences must be Apache-2.0 compatible. Record
  them in the table in `docs/development.md`.
- Significant decisions get an ADR in `docs/adr/` (context, alternatives,
  decision, consequences, open questions).
- Keep docs honest: update the status in `docs/roadmap.md` in the same change
  that alters it. Never describe planned behaviour as implemented.
- Do not install system packages, push, or publish without being asked.

## Environment notes

- Developed on Windows; build paths in tests with `Path::join`.
- `pnpm` was not installed on the development machine as of 2026-12-08 —
  check before starting the desktop increment and ask before installing it globally.
