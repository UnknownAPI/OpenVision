# Design review by surface

The working inventory of the application-wide review of M9.25 (begun 2026-12-14).
*Page* means looked at in a page with made-up answers, light and dark; *component* means
component tests. Neither is the application: what CI has read and what a person has
judged is in the [acceptance review](../m9.25-acceptance-review.md). Nobody has approved the
changes of this table yet.

| Surface | Problem | Now | Seen | Open |
| --- | --- | --- | --- | --- |
| Lists, numbers, colours, dates, suggestions, tooltips, questions | drawn by the browser | one component each, guarded by a test ([rules](design-system.md#controls)) | page, component | menus of the view row, the file, a connection and completions still place themselves |
| Classes of a dataset | every option of every class open at once | list with colour, shape and use; the chosen one opens | page, component | |
| Metadata fields | the same | list and definition | page, component | |
| Properties of a node | documentation and identifiers before the values; pairs as single rows | values first, pairs together, modified point with reset | page, component | |
| Inputs, variables, outputs of a workflow | definition and value of a run mixed | value in the row, definition opens; search; files chosen by type | page, component | order of inputs cannot be changed |
| Constants on node cards | raw JSON | read as text, exact numbers | page, component | |
| New study, search, training | all settings at once | what is needed, then folded parts that say what is set; plan beside the button | page, component | |
| Parameters of extensions | no default, no way back | default named, modified only, search, reset | page, component | |
| Results of studies, searches, trainings | conversational names of metrics | standard terms, verdict with value and limit | page, component | |
| Partitions, versions, import, export, quality | cards of equal weight | the decision first | page, component | |
| Proposals | three equal cards; a sample typed by its identifier; *Try it* | one column, what it applies to, sample found by name, what is missing | page, component | |
| Annotation | letters of the tools did nothing after a button was pressed (found by CI) | they hold in the whole view | component | to be read in CI |
| Calibration and measurement studios | method options without default | rows with default and reset | page, component | results and files pages not yet redone |
| Keys | *none*, *No keys* | *Assign*, *Remove shortcut* | page | |
| Learning Center | conversational titles | names of the subject | page, component | concepts and node texts not revised |
| Panel below the graph, resources | | wording | page, without data | with a run, a debug session and recordings |
| Versions, Task Center, node library, palette | | | page | no finding yet; not reviewed with much content |

Not done: the whole window at narrow widths with every popup open, the keyboard alone through
each way, and a comparison on macOS and Linux.
