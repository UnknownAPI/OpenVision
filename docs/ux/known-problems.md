# Known problems of the interface

Recorded 2026-12-13 for M9.25. The first part is the owner's judgement, the
second was read in the code. This is **not** the audit of M9.25-A: the
application was not operated for it, nobody was observed, nothing was timed.

## Said by the owner

- Too many options, panels, settings, diagnostics and tools are visible at once.
- The application is increasingly hard to find one's way in.
- Refinement, responsiveness, organisation and the quality of interaction are
  not at the level wanted; dragging a node should feel like picking a thing up
  and putting it down.

## Read in the code

| # | Problem | Where | Section |
| --- | --- | --- | --- |
| 1 | Six areas are always there: library, workflow panel, graph, bottom panel, inspector, viewer. Only the viewer can be enlarged; none can be closed | `App.svelte` | 16, 18, 20 |
| 2 | Sizes of the areas are not remembered | `App.svelte` (no stored layout) | 20, 21 |
| 3 | The theme is dark at every start, whatever was chosen and whatever the system says | `state/app.svelte.ts`, `setTheme` | 14 |
| 4 | Calibration and datasets take the place of the editor: a workflow and the dataset it is evaluated on cannot be seen together | `App.svelte`, if/else of the studios | 16, 20 |
| 5 | Training is the last of seven tabs of a dataset; whoever looks for "train" in the toolbar does not find it | `data/DatasetStudio.svelte` | 17 |
| 6 | One document at a time, no tabs, no recent files | `AppModel` | 16, 60, 82 |
| 7 | No list of commands and no command palette. Keys are handled in each component, with different rules | `App.svelte`, `ImageViewer.svelte`, `AnnotationCanvas.svelte`, the studios | 58, 59, 77 |
| 8 | Keys are told in tooltips only | `Toolbar.svelte` and others | 62, 77 |
| 9 | The toolbar holds file, studios, undo, validation, run, debugging and status in one row; most of its file buttons are icons without a word | `Toolbar.svelte` | 16, 18 |
| 10 | The library shows every entry with two lines of description, subgraph management and a form for new ones above the nodes; no favourites, no recent ones, no choice by what fits | `NodeLibrary.svelte` | 26 |
| 11 | A node is dragged with the drag and drop of the browser: its own thumbnail, no preview of the node, no guides, no snapping, no scrolling at the edge. Since M9 `e2e/interaction.mjs` drags one and measures it | `graph/dnd.svelte.ts`, `GraphCanvas.svelte` | 27, 29 |
| 12 | Structured operations (branches, loops) look like nodes in the library and cannot be dragged | `NodeLibrary.svelte` | 26, 27 |
| 13 | A wire dropped on empty canvas offers nothing; a node cannot be put into a wire | `GraphCanvas.svelte` | 30, 31 |
| 14 | No way to a node by keyboard from the library to the graph other than tabbing through every entry | `NodeLibrary.svelte` | 27, 91 |
| 15 | Text of 10 px in over a hundred places, some of 9 px | components | 13, 80, 89 |
| 16 | Motion is three or four unrelated pieces (view movements of 200 ms, transitions of buttons and fields); *reduced motion* is not looked at | `GraphCanvas.svelte`, `components/ui` | 23, 90 |
| 17 | Two components hold much at once: the viewer (1 886 lines) and the inspector (721) | `ImageViewer.svelte`, `Inspector.svelte` | 84 |
| 18 | Messages come as bars across the window, which move everything below them | `App.svelte`, the studios | 73 |
| 19 | Progress of data, batch, calibration and training is shown in four places and only where one is at that moment | `docs/specifications/m9.25-integrated-engineering-experience.md`, *What exists* | 70, 71 |

What works and should survive: changes are commands with one undo step each;
fit and compatibility come from the backend and not from the interface; results
out of date are marked; a run overtaken by another is refused; frozen versions
and proposals look different from truth; an answer to a prompt on another sample
is dropped.
