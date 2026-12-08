# ADR 0009 — Editor layout in a sidecar file

Status: accepted (2026-12-08)

## Context

Invariant 5 says workflow files are semantic only. Node positions, the
viewport and similar editor state still have to be stored somewhere, and
moving a node must not produce a diff in the file that defines an inspection.

## Alternatives

1. An `editor` section inside the workflow file. One file to move around;
   every drag changes the file that quality and review processes track.
2. A sidecar file per workflow.
3. A per-user store outside the project (application data directory). No
   files next to the workflow; layout is lost when the project is shared.
4. One layout file per project. There is no project manifest yet.

## Decision

Option 2: `name.ovflow.json` → `name.ovflow.layout.json`, format
`openvision.layout`, `format_version` 1, containing the viewport, per-node
position and collapsed state, and the editor's run inputs. Written
deterministically: sorted keys, integer node positions, viewport rounded,
LF, trailing newline. Each file is written only when its content changed.

The layout is never required. Missing → positions are generated from the
graph. Unreadable or of another version → ignored with a warning shown in
the editor, and replaced on the next save. Entries for unknown nodes are
dropped on save.

## Consequences

- `git diff` of a workflow shows semantic changes only; teams may commit or
  ignore layout files as they prefer.
- Renaming or copying a workflow by hand loses its layout unless the sidecar
  is moved too. Generated positions make that a cosmetic loss.
- Run inputs stored here make "open the example and press Run" work without
  putting test values into the workflow.
- The headless CLI never reads the file.

## Open questions

- Visual groups, comments and colours: layout (they do not affect results)
  but they need identifiers and a schema; not designed yet.
- Whether run inputs belong here or in a future project-level "run
  configuration".
