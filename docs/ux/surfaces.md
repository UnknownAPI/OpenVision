# Design review by surface

The working inventory of the application-wide review of M9.25 (begun 2026-12-14).
*Page* means looked at in a page with made-up answers, light and dark; *component* means
component tests. Neither is the application: what CI has read and what a person has
judged is in the [acceptance review](../m9.25-acceptance-review.md). Nobody has approved the
changes of this table yet.

| Surface | Problem | Now | Seen | Open |
| --- | --- | --- | --- | --- |
| Lists, numbers, colours, dates, suggestions, tooltips, questions | drawn by the browser | one component each, guarded by a test ([rules](design-system.md#controls)) | page, component | the menu at the end of a connection belongs to the canvas and keeps its own place |
| Classes of a dataset | every option of every class open at once | list with colour, shape and use; the chosen one opens | page, component | |
| Metadata fields | the same | list and definition | page, component | |
| Properties of a node | documentation and identifiers before the values; pairs as single rows | values first, pairs together, modified point with reset | page, component | |
| Inputs, variables, outputs of a workflow | definition and value of a run mixed | value in the row, definition opens; search; files chosen by type; order and groups by hand or keyboard, advanced groups folded; renamed with every reference; run value made the default on request | page (`bench/arranging.mjs`), component | not looked at in the application |
| Constants on node cards | raw JSON | read as text, exact numbers | page, component | |
| New study, search, training | all settings at once | what is needed, then folded parts that say what is set; plan beside the button | page, component | |
| Parameters of extensions | no default, no way back | default named, modified only, search, reset | page, component | |
| Results of studies, searches, trainings | conversational names of metrics | standard terms, verdict with value and limit | page, component | |
| Partitions, versions, import, export, quality | cards of equal weight | the decision first | page, component | |
| Set up, Label, Check of a dataset | *Proposals* and *Quality* asked for settings before they showed anything; *Set up* came after the tabs that need it | the order of the work, with what waits; steps, keys and a report that fills itself; 38 options folded beside what they belong to, each saying what is set (`data/options.ts`) | page with stand-in answers (light, dark, narrow, empty), component | to be read in CI; not tried by a person in the application |
| Annotation | letters of the tools did nothing after a button was pressed (found by CI) | they hold in the whole view | component | to be read in CI |
| Calibration and measurement studios | method options without default | rows with default and reset | page, component | |
| Keys | *none*, *No keys* | *Assign*, *Remove shortcut* | page | |
| Learning Center | conversational titles; long pages in a narrow panel; no way through a subject; nodes explained by one catalog paragraph | a place of its own with sections, paths, method comparisons, figures, parameter reference; the panel keeps F1 help | page, component | catalog descriptions of nodes still to be revised |
| Dataset and batch panel | samples, runs and results in one row of controls | samples at the left, *Batch run* beside them: what is missing, counts, expected and found | page, component | |
| Debugger, recordings, timings | lists without headings; identifiers of types | call stack, computed values and breakpoints apart; a recording as events and values; types by name; *Expand all* | page, component | |
| Outputs of a node | their buttons did not answer the mouse after they moved into the line that can be dragged (found by CI) | a press on a control is not the beginning of a drag | page with a real pointer, component | to be read in CI |
| Version control, comparison, conflicts | words of our own for what Git has names for | *Staged changes*, *Stage all*, *Incoming*, *Current*; the button says why it cannot commit | page, component | |
| Task Center | raw states and times | titles, local dates, *Failures only* | page, component | |
| Node library, palette | | no finding | page | |
| A shape kept for another sample | never offered when a coordinate was a whole number: the service took `140` for another number than `140.0` (found by CI) | the same shape however its numbers are written (`Geometry::same_as`) | service test | to be read in CI |

**Popups and the keyboard.** `bench/popups.mjs` (part of `pnpm check:window`) opens every popup of
the pages with the keyboard at 960 × 600, the smallest window the application allows: it must lie
inside the window, uncovered and uncut, close with Escape and give the focus back. Then it goes
through each page with Tab: what has the focus must be in sight, show it and have a name. It found,
now corrected: popups that Escape did not close unless one had clicked into them, focus lost with a
popup, buttons without a visible focus, handles between panels without a name, and a stop of Tab on
every connection of the graph. In menus the arrow keys go from entry to entry.
It covers the openers of these pages, not every state of the application.

Not done: whole ways by keyboard alone with real data, a comparison on macOS and Linux, and any
judgement by a person.
