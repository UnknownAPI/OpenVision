# Audit of the interface as it is

2026-12-14, commit `176bf19` (M9). What was done: the code of every surface was
read, 14 films and 58 pictures of the application were made in CI (workflow
*Recordings*, artefacts `films` and `pictures-application`), of which Claude looked
through three films (first workflow, Dataset Studio, interaction) and one picture,
and the visible controls were counted in the editor of a build without the shell. What was **not** done: nobody was
watched working, and no person has confirmed these findings. Single problems are
in [known-problems.md](known-problems.md); what follows is their order.

## In one paragraph

Everything the program can do is on the screen, sorted by *which part of the
program* it belongs to and not by what somebody is doing. Opening a workflow of 35
nodes shows 62 controls before anything is selected, and gives the graph 37 % and the
picture under a tenth of the window. The three large places (editor, Dataset Studio,
Calibration Studio) replace each other, so the picture, the rule that judges it
and the picture it was wrong about are never side by side, and going from one to
another forgets what was set up in the first.

## The places and what they show

| Place | How one gets there | Controls at once | Further levels inside |
| --- | --- | --- | --- |
| Editor | always, if no studio is open | 62 with nothing selected; the inspector adds those of the node | 6 tabs below |
| – Image viewer | always, lower right | 12, and 12 more per overlay layer | layers, measuring, histogram, profile |
| Dataset Studio | button in the toolbar; replaces the editor | 14 in its frame | 7 tabs |
| – Samples | tab | about 47 with one sample selected | |
| – Annotate | tab | about 35 | |
| – Classes, partitions, files | tab | 2 to 25 | 6 parts |
| – Quality | tab | 8 to 11 | 7 parts |
| – Evaluate | tab | | list, 4 views, 6 tabs in a study: three levels |
| – Train | tab | 22 and more for a new training | 4 lists, 7 views |
| Calibration Studio | button in the toolbar; replaces the editor | about 30 and every setting of the method | 4 tabs |

## What is wrong with the arrangement

**By part of the program, not by work.** Training is the seventh tab of a dataset;
debugging, timings and the batch of a dataset are tabs of one panel, so looking at
one hides the other, and a run takes the panel for itself. The editor has a
*Dataset* tab and the toolbar a *Datasets* button; they are unrelated things.

**One place at a time.** A studio takes the editor out of the page. Lost each time:
zoom and tool of the viewer, all measurements, opened rows of the timings, the
search in the library. Inside the Dataset Studio every change of tab loses
scrolling, drafts and reports.

**Nothing has an address.** There are no tabs, no recent files, no going back, no
list of commands. Twelve texts tell the person to go to a place (*freeze a version
first*) without taking them there.

**The way from a result to its cause is cut.** A problem selects its node but does
not bring it into view; samples a batch got wrong cannot be listed; a wrong result of a
study cannot be run in the graph; a threshold found in a study cannot be put into
the workflow.

**Every look at a detail is undone.** Each run fits the picture again, so whoever
tunes a setting while looking at a scratch zooms in after every run.

## Tasks of an engineer

Counted from the code and the films, with the keyboard not used. *Places* is how
often the whole window changes.

| Task | Today | Places |
| --- | --- | --- |
| Say why one part was rejected | run; *Results*; read which value is false; find the node that gives it by eye; click it; find its picture in the viewer's list | 1 |
| Tune a setting on one detail | select the node; scroll the inspector; type; run; **zoom in again**; repeat | 1 |
| Add a node between two others | search; drag its name; drop it anywhere; pull two wires; remove the old one; move it: three to five undo steps | 1 |
| See what a change does to all pictures | open *Dataset*; open a file; run the batch; read counts; the wrong ones cannot be listed | 1 |
| From a wrong sample of a study to the rule | *Evaluate*; study; sample; note its name; leave the studio; load the picture by hand; run | 2, and the way back |
| Use a calibration in a workflow | leave the editor; make it; *Use in the workflow*; go back to see what changed | 2 |
| Train on corrected samples | Datasets; *Train*; be told to freeze a version; find *Versions* in another tab; freeze; return; start again | 1, three tabs |

## Keys

The table of keys and their conflicts was made for M9; the two conflicts that
changed more than one thing at once are corrected there (`176bf19`). What remains:

- studios have keys of their own, and most keys of the editor end at their door;
- the arrows mean five things (walk through samples, move the picture, nudge, run
  the next sample, move a node);
- the same place fits with `0` everywhere but in the graph;
- `Ctrl+S` works in the Calibration Studio and does nothing in the Dataset Studio.

## Waiting

| Work | Progress | Can be stopped |
| --- | --- | --- |
| Run, debug run | counts | yes |
| Batch, long work on a dataset, calibration | n of m | yes |
| Training, search | epochs or trials, bar | yes |
| Profile, recording | a button that cannot be pressed | **no** |
| Comparing, agreement, preview of a partition, history | **nothing** | no |
| Pixels of a picture | **nothing** | older ones are dropped |

Five looks for one idea. At `176bf19` nothing said that a stop had been asked for
until the work had ended, which matters where a library cannot be interrupted; since
then the button says *Stopping…* at once. A second long operation on
one dataset is ignored without a word.

## What works and stays

Changes are commands with one undo each. What fits a port is answered by the
engine. A result out of date is marked. Frozen versions and proposals look
different from truth. Painting, moving a region, moving a node and changing the
size of a panel follow the hand without a late picture up to 1000 nodes
([interaction-performance.md](../interaction-performance.md)).

## What follows from it

1. Work decides what is on the screen; parts of the program do not.
2. Everything that can be opened is a document with a tab, and documents lie
   beside each other. Studios stop being places.
3. One inspector, which shows what is selected and nothing else.
4. Every result leads to its cause, and back.
5. What is done rarely is found by its name, not by its button.

[concepts.md](concepts.md) says in which three ways this was tried.

## Inventory of the window as it is now

2026-12-15, read in the code of `apps/desktop/src` (not operated by a person). The
top of this page is the audit of M9; this part lists what the window holds today, place by
place, with the test ids by which the scenarios find it. Interactions of these surfaces are
in [interactions.md](interactions.md).

### Places and what crosses them

| Surface | Code | Reached by | What it holds |
| --- | --- | --- | --- |
| Place switch | `shell/PlaceSwitch.svelte`, `shell/places.ts` | always, top left | Workflow (Alt 1, `open-workflow`), Datasets (Alt 2, `open-data`), Calibration (Alt 3, `open-studio`), Learning (Alt 4, `open-learn`); places of extensions after them |
| List of everything | `shell/CommandPalette.svelte` (`palette`) | Ctrl K, Ctrl P | commands, open workflows, project files, nodes and kinds of node, lessons; `>`, `?`, `@` narrow it; the last twelve first |
| Commands | `shell/commands.ts` | the list, keys, menus | groups File, Edit, Graph, Run, View, Go, the views of the side panel (Ctrl 1 to 9) and the arrangements; outside the workflow place only those marked `anywhere` act |
| Keys | `shell/KeyList.svelte` (`keys`) | *Keys…* | a search, rows by group, new keys by pressing them (`keys-take`), back to the usual ones (`keys-usual`) |
| Background tasks | `panels/Tasks.svelte` (`tasks`), sign `tasks-open` in the top bar | the sign, *Background tasks* | *At work* and *Finished* (with *Failures only*), per row progress, *Stop*, the way to the result, details |

### Workflow: running and debugging

| Surface | Code | Reached by | What it holds |
| --- | --- | --- | --- |
| Run bar | `shell/RunBar.svelte` | below the graph | *Run* (F5), *Debug* (`debug-run`, Ctrl F5; Shift: stop at the first node), *Cancel* (`run-cancel`, Shift F5) while it runs |
| Steps of a debug run | `panels/Toolbar.svelte` (`debug-controls`) | only during a debug run | Continue (F8), Step over (F10), Step into (F11), Step out (Shift F11), Pause; a node's own step and breakpoint on the graph |
| Debug view | `panels/DebugPanel.svelte` (`debug-panel`), in the panel below (Ctrl J) | a debug run shows it | while it stands: the node and why, an expression to evaluate or watch, watches, call stack, values (view, pin), variables, enclosing graphs; breakpoints with condition and iteration, *Pause on* failure or rejected part; otherwise help and recordings |
| Experiment | `panels/ExperimentPanel.svelte` (`experiment`), a tab of the panel below | *Move changes to an experiment…*, *Move to experiment* in the changes, an `.ovexp.json` | *Run both*, *Apply to workflow*, the changes with their state, the outputs saved beside changed; closing keeps the file |

### Datasets (Alt 2)

| Surface | Code | What it holds |
| --- | --- | --- |
| No dataset open | `data/DataHome.svelte` | two parts: *New dataset* (name, licence of the pictures, *Choose empty folder…*) and *Open* (a folder, found datasets, recent ones) |
| Dataset | `data/DatasetStudio.svelte` (`dataset-studio`) | header: name, version (draft or frozen), *Journey*, undo and redo, *Freeze…*, what works with *Cancel*, *More* (author, close, back to the workflow); bars for an error and a notice; five tabs in the order of the work (`data-tab-*`): Set up, Label, Check, Train, Evaluate, each with a count of what waits, and beside them Samples and Annotate; *Back* to where one came from |
| Samples | `data/DataSamples.svelte`, `DataFilter.svelte` | table or grid, groups, columns; words, conditions as chips, order, grouping, saved views |
| Annotate | `data/DataAnnotate.svelte` and its canvas, tools and inspector | see the `annotate.*` interactions |
| Label | `data/DataLabel.svelte`, `LabelSources.svelte` | pictures and one large; all, without a label, each class, suggested; keys; *Suggest labels* with its sources; what was found before it is stored; accept the rest; options folded below (which pictures, sources in full, many at once and shapes) |
| Set up | `data/DataSetup.svelte` | three steps, done or missing: pictures (choose, preview, *Import*), what a part can be (classes, accepted or not), what is kept for the test (a share, per class); folded under each its options, and the dataset itself (description, metadata fields, versions, exports, author) |
| Check | `data/DataCheck.svelte`, `findings.ts` | a report that fills itself: findings with pictures and a way to put them right, how many of each class, what could not be looked at, what was not found; each check with its settings as an option |
| Evaluate | `data/DataEvaluate.svelte` | studies and searches on the left; a new study (`study-form`), a study with six tabs (Summary, Results, Thresholds, Measurement, Compare, Report), a search (progress, trade-off, trials) |
| Train | `train/TrainStudio.svelte` (`train`) | trainings (marked to train or compare together), models, active learning, compute environment; seven views: new training, training, comparison, model, selection, queue, computer |
| — new training | `train/TrainNew.svelte` | version, task, architecture, presets, parameters, variations, device; *Save without training*, *Validate*, *Train* |
| — training | `train/TrainExperiment.svelte` | state, *Train*, *Stop*, *Delete…*, curves, log, checkpoints, sweep, configuration, report, *Export model* |
| — model | `train/TrainModelView.svelte` | stage, evidence, *Evaluate* on a chosen partition, verify, approve, retire, variants, delete, open the workflow |

### Calibration (Alt 3)

| Surface | Code | What it holds |
| --- | --- | --- |
| Studio | `studio/CalibrationStudio.svelte` (`calibration-studio`) | header: file, *Save* (Ctrl S), *More*, undo and redo, what works with *Cancel*, *Calibrate*, *Back to the workflow*; three panes: views, picture, steps |
| Views | `studio/StudioViews.svelte` | pictures with role, detection, use, removal; features left out and taken back |
| Picture | `studio/StudioViewer.svelte` | correction (original, undistorted, valid pixels, rectified plane, its mask), tools, layers |
| Steps | `studio/StudioSetup.svelte` | Target, Target images, Calibration, Validation, each folding; the next thing to do above them |
| Results | `studio/StudioResults.svelte` | errors, warnings, plots, *Save calibration…*, *Use … in workflow* |
| Measure | `studio/StudioMeasure.svelte` | measuring tools, limits and verdicts |
| Calibrations | `studio/StudioFiles.svelte` | files of calibrations: open, compare two, mark approved or invalid with a note, check against a picture, use in the workflow |

There is **no vision studio** as a surface: `e2e/vision-studio.mjs` is the M5
demonstration of a workflow with a dataset played through, layers of the viewer, a batch
and a debug stop, all in the workflow place.

### What follows from the inventory

- Training is still a tab of a dataset, not a place; its seven views live inside it.
- The datasets place has three levels (tab, part or side list, view) in Set up, Evaluate
  and Train.
- Debugging, experiments and timings share the panel below the graph; the debug steps
  appear in the bar below the graph only while a debug run is there.
- No test presses the split of partitions, *Step into* and *Step out*, the stop of a
  training, or the export of a dataset (gaps found while reading the tests).
