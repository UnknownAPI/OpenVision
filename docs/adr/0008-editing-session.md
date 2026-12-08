# ADR 0008 — Editing session: commands, snapshots, snapshot undo

Status: accepted (2026-12-08)

## Context

A frontend has to edit workflows, and principle 1 of the project says the
backend owns them. Something must sit between the engine (which compiles and
runs a `Workflow`) and a user interface (which adds nodes and drags
connections). It has to be testable without a window and usable by more than
one kind of frontend.

## Alternatives

1. **The frontend owns the graph** and sends the whole workflow to the
   backend to validate, run and save. Simple, but creates a second model of
   the workflow in TypeScript, with its own rules for what an edit means.
2. **Commands in, patches out.** The backend applies a command and returns a
   diff for the frontend to apply to its copy. Minimal traffic; two copies
   that must be kept consistent, and a patch format to design and version.
3. **Commands in, snapshots out.** The backend applies a command and returns
   the complete document state.
4. Put this logic into the Tauri crate directly.

For undo: (a) inverse commands, (b) snapshots of the workflow, (c) a
persistent data structure with structural sharing.

## Decision

Option 3, in a new crate `ov-session` that depends on `ov-core` and
`ov-engine` only. A `Session` owns one workflow. `apply(EditCommand)` is
all-or-nothing; every operation that can change the document is followed by a
`DocumentState` snapshot containing the workflow, the layout, the validation
diagnostics and the undo/dirty flags.

Undo is (b): each semantic change pushes the previous `Workflow` on a bounded
stack (200). `dirty` is computed by comparing with the last saved workflow.

Commands must make structural sense (existing node, existing port) but may
leave the workflow invalid; validity is reported by diagnostics, never
enforced by refusing edits.

## Consequences

- The frontend contains no editing rules and cannot drift from the backend.
  Its tests are about rendering snapshots.
- A snapshot is serialized after every operation. Measured on the example
  (7 nodes): about 4 kB. Acceptable to at least hundreds of nodes; beyond
  that, option 2 can be introduced behind the same commands.
- Snapshot undo costs one workflow clone per edit — small, since a workflow
  holds no images — and makes undo trivially correct for every present and
  future command.
- The crate boundary keeps Tauri out of the logic: all 27 session tests run
  headlessly.

## Open questions

- Grouping several commands into one undo step (a paste, an auto-layout).
- Whether layout changes should join the undo history.
- Multiple documents: one session each, or a document table inside one.
