# ADR 0014 — Workflow format migration

Status: accepted (Milestone 2).

## Context

Milestone 2 changes what a workflow file can contain (structured types,
composite constants, type arguments; later variables and expression
bindings). Files written by Milestone 1 (`format_version` 1) exist and must
keep working. Invariant 5 requires a version bump and a migration for every
schema change. The specification for this milestone adds: no silent
overwrite, and unknown nodes and types must survive.

## Alternatives

1. **Keep version 1 and only add optional fields.** No migration code, but a
   Milestone-1 build would then open a file containing constructs it does not
   understand and fail with a confusing "unknown field" error — or, worse,
   with a lenient parser, drop them on save.
2. **Migrate on disk when opening.** Simple model ("files are always
   current"), but opening a file would modify it; a failed or unwanted
   upgrade destroys the original, and a read-only tool such as `ov run`
   would write.
3. **Migrate in memory, write only on an explicit save, keep a backup.**
   Chosen.
4. **Typed structs per historical version** (`WorkflowV1`, `WorkflowV2`, …
   with `From` conversions). Strongest typing, but every version's full
   schema must be kept compiling forever. Rejected for now in favour of
   migrating the JSON document; can be introduced for a version whose
   migration is too intricate for that.

## Decision

- `WORKFLOW_FORMAT_VERSION` is bumped whenever a file written by the new
  build could be misread by the previous one. Milestone 2 is version 2.
- `Workflow::from_json` checks the header first, refuses versions outside
  `OLDEST_WORKFLOW_FORMAT_VERSION ..= WORKFLOW_FORMAT_VERSION` with a
  specific error, and otherwise applies `migrate_one(document, n)` for each
  step `n → n+1` on the parsed JSON before deserializing the current schema.
  `from_json_migrating` reports the migration to the caller.
- Reading never writes. The CLI's reading commands leave files alone;
  `ov migrate --write` and the editor's Save are the only writers. Both copy
  the original to `<file>.v<N>.bak` first and never replace an existing
  backup (the CLI refuses; the session keeps the older backup).
- The editor does not mark a migrated document as modified (its content did
  not change) but shows that it was upgraded until it is saved.
- Version 1 → 2 is the identity apart from the version number, because
  version 2 only adds forms. The step function exists so that the next
  change has a tested place to go.
- The exact Milestone-1 file is kept as a test fixture. Each future version
  adds its own fixture; fixtures are never regenerated.
- Unknown node types and data types are data, not errors, at load time: the
  document keeps them and validation reports them.

## Consequences

- A version-2 file cannot be opened by a Milestone-1 build (it reports the
  unsupported version). Downgrading is not supported.
- Migration code works on untyped JSON and must be covered by fixture tests,
  since the compiler does not check it.
- The backup file sits next to the workflow and is the user's to delete.

## Open questions

- Whether project-level migration (many files, one lockfile) should be
  transactional once projects exist.
- Migration of *node definitions* across `type_version` changes is not
  addressed here; today a mismatch is a warning.
