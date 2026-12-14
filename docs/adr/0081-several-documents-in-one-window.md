# ADR 0081: several documents in one window, and what a window keeps

Status: accepted (M9.25)

## Context

The desktop shell held one `Session`; opening a file took the place of the one
that was open, with a question when something was not saved. The approved
window needs tabs, two workflows beside each other and a window that is found
again as one left it. Widths of the panels came from a library that shares the
window in percent: on a wide window the panels grew instead of the graph.

## Alternatives

- One session that holds several workflows: every operation of `ov-session`
  would name a document, also for the CLI and MCP, which have one.
- One window of the system per document: no graph beside another with one
  inspector; the clipboard, studios and tasks would exist several times.
- The layout in the backend or beside the workflow file: how a window looks is
  no property of a workflow, and belongs to one person and one machine.

## Decision

- **A document is a session of its own** in the desktop shell (`documents.rs`).
  It has a number that is never given twice; a command names it with the argument
  `document`. `ov-session` knows nothing of it. A document may be closed while
  a run of it still answers: the answer finds the closed document and is
  dropped. Closing cancels its run.
- **Image handles say whose they are**: a session numbers its images from
  `document × 2³²`, so that an image is found without naming the document.
- In the frontend an `AppModel` is one document and a `Workbench` the window:
  documents, the one or two that are shown, clipboard, studios, tasks, project.
- A file is opened in the place of an empty document, otherwise beside the
  others. A file that is open already is shown, whatever way its path is written.
- **Boxes in pixels** are computed by one pure function
  (`shell/layout.ts`): the window's growth goes to the graph and the picture. Too
  small a window makes panels smaller first and then leaves one out, without
  forgetting that it was wanted.
- **Three stores** in the web view's own storage (`shell/kept.ts`), each with a
  version and each value checked when it is read; what is not valid counts as
  not kept, part by part:

| Store | Holds | Belongs to |
| --- | --- | --- |
| `openvision.window` | sizes, what is open, pinned subjects, theme | the person |
| `openvision.projects` | open documents, the one shown, searches and folded folders | a folder |
| `openvision.places` | selection, subgraph, lower panel, picture, scroll positions | a file |

  Positions of nodes and the viewport stay in the layout file beside the
  workflow. Nothing of this enters a workflow file.
- What can be done is registered once (`commands` in the extension registry);
  menu, keys and the list of everything read it there.

## Consequences

- Opening a file asks nothing any more; closing a document with unsaved work does.
- Every open document keeps its session and the images of its last run in memory.
- The studios (datasets, calibration) exist once per window.

## Open questions

- A bound on the memory all open documents use together; today each has its own.
- Groups of tabs, and more than two places, only if work shows a need.
