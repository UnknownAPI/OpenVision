# ADR 0031: Layout steps in the undo history, and canvas notes

## Context

Until Milestone 5 undo covered the workflow only: moving, collapsing and
grouping nodes could not be undone (`docs/desktop.md` listed it as a
limitation). The milestone asks for layout history and for comments on the
canvas, with presentation data kept out of the workflow file.

## Alternatives

1. **A second, editor-side history for layout.** Two histories that Ctrl+Z
   would have to interleave; the frontend would hold layout state the
   backend does not know about (against invariant 3).
2. **Comments as nodes of the workflow.** A comment would then be part of
   the semantic document, change its revision and appear to programs and
   agents as something to execute.
3. **One history in the session with two kinds of step** (chosen).

## Decision

- `Session` keeps one history of `Step::Document(Workflow)` and
  `Step::Layout(Layout)`. `MoveNodes`, `SetCollapsed`, `SetGroup` and
  `SetComment` (also `Within` a subgraph) record the previous layout when
  they change something; the viewport and run values do not. Undoing a
  layout step changes no revision; undoing a document step keeps node
  positions as before.
- Notes are `CanvasComment { text, x, y, width?, color? }` in the layout
  sidecar (`comments`, per graph), set with `LayoutUpdate::SetComment`. A
  note without text is removed. Groups get an optional `color`.
- The layout file goes to version 4 only when it has a note or a coloured
  group; otherwise it keeps the oldest version that holds its content.

## Consequences

- Ctrl+Z after a drag puts the nodes back, as people expect, and a drag is
  one step.
- A layout step holds a copy of the layout; with the 200-step bound this is
  small next to the workflow snapshots.
- MCP and the CLI do not change the layout, so their histories hold
  document steps only.

## Open questions

- Notes are not attached to nodes and do not move with them.
- Undo of a layout step does not move the viewport to where it happened.
