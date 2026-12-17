# Known problems of the interface

Recorded 2026-12-13 for M9.25. The first part is the owner's judgement, the
others were read in the code. How they hang together is in the
[audit](audit.md). Nobody was observed for it.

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

## Found by the audit

The order is the harm done, as judged by whoever read the code.

| # | Problem | State |
| --- | --- | --- |
| 20 | Closing the window lost unsaved work without a question | corrected in M9 (`176bf19`) |
| 21 | `Delete` and `Ctrl+Z` in the viewer also changed the workflow | corrected in M9 |
| 22 | Every run fits the picture again: zoom and place are lost | corrected in M9.25: another picture of the same size keeps the view |
| 23 | Choosing a node in *Problems*, *Timings*, the list of nodes or *Resources* does not bring it into view | corrected in M9.25: the graph goes there, if it is not in sight |
| 24 | The review queue showed one picture on many cards | corrected in M9 |
| 25 | Opening a studio throws away all measurements and the state of the viewer | corrected in M9.25: measurements with their undo steps belong to the document |
| 26 | Following a finding destroys the report and the person's filter | corrected in M9.25: *Back* brings both again; a report of an earlier state says so |
| 27 | Text typed for one experiment or model stayed for the next | corrected in M9 |
| 28 | *Divide*, *Import* and *Proposals* could do something else than was previewed | corrected in M9 |
| 29 | The list of samples loses its place after every annotated sample | corrected: place, size and order are kept, and the sample worked on is brought into sight |
| 30 | Messages of errors vanish with the next success, also of panning the graph | corrected in M9.25: an error stays until something a person does succeeds |
| 31 | Samples a batch got wrong cannot be listed | corrected in M9.25: by the count of disagreements, or by outcome |
| 32 | A node moved with the arrows was not stored | corrected in M9 |
| 33 | Removing a class with its annotations, a field, a partition, or withdrawing a calibration asks nothing; removing samples, which can be undone, asks | corrected in M9.25: each says what goes and that undo brings it back; withdrawing needs a reason |
| 34 | A click on a sample does nothing, without a word, when the workflow has no text input | corrected in M9.25: it says what is missing |
| 35 | A second long operation on a dataset is ignored in silence | corrected in M9.25: it says what is still going on |
| 36 | Choosing a range skips rows that are not loaded | corrected in M9.25: they are asked for and added |
| 37 | Many questions to a dataset show no waiting | corrected in M9.25: said when an answer takes longer than half a second |
| 38 | Breakpoints and watches go along into another document | corrected in M9.25 |
| 39 | *Next* in annotation uses an old place after the filter changed | corrected in M9.25: the sample is found again in the changed list |
| 40 | A run by hand always takes the panel below, also from *Debug* | corrected in M9.25: what is looked at stays; only *Problems* and *Results* change places |
| 41 | Every nudge of an annotation is one change, one undo and a reload of all rows | corrected in M9.25: presses in a row are one change when they rest |
| 42 | Sample names, paths of settings and ranges have to be typed from memory | corrected in M9.25 for files and samples: both are found by name; ranges are still typed |
| 43 | An incomplete filter does nothing and says nothing; saved views cannot be renamed or removed | corrected in M9.25 |
| 44 | An invalid number stays in its field without a message | corrected in M9.25: it says what it needs, and Escape brings the old one back |
| 45 | The dataset panel of the editor draws every row | corrected in M9.25: from 300 samples on only what is looked at |
| 46 | Words nobody will look for: *Go on from it*, *What gives labels away*, *And another* | corrected in M9.25 |
| 47 | The wheel zooms by four rules in four pictures | corrected in M9.25: one rule, also where the system enlarges the screen |
| 48 | Scrolling samples painted the whole list again at every turn; pictures came in the order asked, also for cards long gone | corrected in M9.25 ([causes](../interaction-performance.md#finding-causes-components-alone-in-a-page)) |
| 49 | A turn of the wheel zoomed half as far where Windows enlarges to 200 % (found by `hidpi.mjs`) | corrected in M9.25 |
| 50 | A very small picture could not be enlarged: it filled the panel at the largest scale there was (found by `foreground-ratio.mjs`) | corrected in M9.25 |
| 51 | The range of a number never reached its field: values outside it were refused by the backend only, without a word at the field | corrected in M9.25 |
| 52 | Overlays of another frame that could not be placed were left out in silence | corrected in M9.25: the viewer says why |
| 53 | `inspection.mjs` failed now and then, on an overlay that was not switched on (2 of 10 repetitions in CI, run 49311752289). The cause was the application: what an expression reads was written a moment after the node was selected, on a line of its own, and pushed the outputs down under the pointer. The line now has its place before the answer comes. Since then 10 of 10 repetitions passed (run 49317271963 on `69d39f3`) | corrected in M9.25 |
| 54 | In a picture panel under 300 px the line below the picture cut off what it says (found by `vision-studio.mjs` and `hidpi.mjs`) | corrected in M9.25: such a panel has two lines, always, so that nothing moves |
| 56 | The list of edges under a plot said positions with one digit less than before the plots were redone (found by `measurement.mjs`, run 49327682617) | corrected in M9.25: what is read has at least two places behind the point |
| 55 | After the viewer was maximised with its button, its keys did nothing until one clicked the picture (found by `picture.mjs`) | corrected in M9.25 |
| 56 | Several numbers of a study, and the trials of a search, could not be followed to the samples or settings behind them | corrected in M9.25 for studies and searches |
| 57 | After a button beside the picture was pressed, the letters of the annotation tools and *next sample* did nothing (found by `picture.mjs`, run 49381878328) | corrected in M9.25: they hold in the whole view, except where one types or chooses |

What works and should survive: changes are commands with one undo step each;
fit and compatibility come from the backend and not from the interface; results
out of date are marked; a run overtaken by another is refused; frozen versions
and proposals look different from truth; an answer to a prompt on another sample
is dropped.
