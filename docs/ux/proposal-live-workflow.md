# Proposal: the workflow, live, with its dataset

**Status: a proposal, written 2026-12-21. Nothing of it is in the application,
and it is not part of M9.25.** On the same day the owner made it milestone 9.4,
between M9.25 and M9.5; what that milestone must deliver is in its
[specification](../specifications/m9.4-live-workflow-and-dataset.md), which
holds where the two differ, and which was begun on 2026-12-22. Two prototype pages show it (`apps/desktop/prototypes`, `#/live` and
`#/data`, see the [README](../../apps/desktop/prototypes/README.md) there); they
compute everything with stand-ins in the page, so they show how it would feel
and say nothing about how OpenVision behaves.

Who looked at it, and at what: the pages were driven by script in a browser, in
dark and light, at 1500 and 900 pixels width, and the owner saw them while they
were built and tried them by hand (said on 2026-12-22). What that changed: a row of
the library keeps its height, and a node is taken from the library, carried and
added as M9.25 has it. Nobody was observed using them, and a keyboard alone,
reduced motion and touch were not tried.

## What it is for

A workflow is built on one picture and judged on many, and the two happen in
different places today.

| Separation | Where it is |
| --- | --- |
| The Datasets place replaces the graph: a workflow and the dataset it is judged on cannot be seen together | [known problem 4](known-problems.md) |
| Two kinds of dataset: the panel under the graph reads a list of pictures with an expected classification; annotations, versions and training are another system | `ov-session/src/dataset.rs`; `ov-data`, ADR 0066 to 0068 |
| A study or a proposal names its workflow by path, so it runs the saved file, not what is open and changed | `WorkflowUse::path`, `ov-eval/src/service.rs` |
| Training takes a sample's picture and fits it to the model (letterbox, stretch, centre square); it cannot take what a node gives | `Fit`, `ov-train/src/prepare.rs` |

The last one costs quality that is already measured: PaDiM on VisA pcb1 reaches
AUROC 0.86 on the pictures as taken and 0.99 on aligned boards, with no
decision for 11 of 100 boards
([examples/model-training](../../examples/model-training/README.md)). Getting
there took a script outside the application (`hybrid.mjs`) that exported the
aligned pictures, built a second dataset and rewired the workflow.

The owner's judgement of the Dataset Studio is the other reason: the Proposals
tab does not say what to do in it, Quality, Evaluate and Train are forms around
an operation of the backend, and Set up comes fourth although nothing can be
annotated before it.

## The idea

Connecting two nodes is the one thing in the product that is simple, for five
reasons: you act on the thing itself; you see what will happen before you let
go; what cannot work cannot be done; letting go keeps it and Escape or undo
takes it back; the result stays where you made it. The proposal holds every
step, from the first picture to a proven inspection, to that standard.

Two things follow.

- **The graph shows what a change does**, on this picture and on every picture
  of the dataset, before the change is made.
- **The dataset is in the workflow** as the pictures it is judged on, with what
  people said of them. The Dataset Studio stays the place for curation, and its
  tabs follow what a person wants to do instead of the operation behind it.

They are not merged into one place. A workflow is opened with a dataset; it
never names one, because it must run on the line without it (a workflow never
holds images or sample lists, `ov-session/src/dataset.rs`).

## The live graph

### What a value on the graph can be

| State | Meaning | Look |
| --- | --- | --- |
| Current | A result of this workflow on this picture | Plain |
| Preview | What the change in the hand would give; nothing is changed | Dashed outline and a word ("Preview", "If connected", "If added", "If inserted", "If muted") |
| Changed | Kept, and different from before | Outline in the accent colour, the value as "12 → 15" |
| Same | Kept, computed again, identical | Nothing, deliberately: that a change did nothing is information |
| Waiting | From before the change, not computed yet | Faded |

"Changed" would use the outline that comparing with a saved version already
draws, so a difference looks the same everywhere.

### Behaviours

1. **Pictures on the nodes.** A node shows one picture: its first image output,
   else its first output with shapes drawn over their picture. The area has a
   fixed height. Zoomed far out a node is picture and name. Three densities
   (names, ports, pictures) are layout and never the workflow file.
2. **Looking by resting.** Resting on a node's picture, an output or a wire
   shows that value in the viewer until the pointer leaves. Selection and
   document do not change; the viewer keeps its zoom and place.
3. **A change in the hand.** A number being pulled, a wire held over a port that
   fits, a row highlighted in the list of nodes that fit, a node held over a
   wire: after a moment of rest the graph shows the workflow as it would be,
   with everything behind the change. Leaving takes the look away; letting go
   keeps exactly what was shown, as one command and one undo step.
4. **One line says what the change did**: the state, what changed, the outputs
   on this picture, and over the dataset "fixes 5, breaks 2" against the labels.
   It is the state chip below the graph, not a new one. Pressing it lists the
   pictures that changed.
5. **Before.** Holding `B` shows graph and viewer as they were.
6. **What moves this?** On an output, the values before it are listed, the
   nearest to changing it first, each with the stretch over which the output
   stays the same. One value is swept at a time and the list says so.
7. **Muting.** `M` or "Mute" shows the workflow as if the selected node were not
   there: what read it reads what it read. Held, the key looks only as long as
   it is down. Enter takes the node out as one step. A node nothing can stand in
   for says why.
8. **The outcome and its checks.** The node that says what the part is asks its
   checks in their order; each check is a wire with a class of the dataset
   ("No → Bad"). A Yes or No dragged onto its free row becomes a check, and the
   line says how many pictures that fixes before it is let go.
9. **Labels where the results are.** The label of a picture is beside its result
   on the strip, on the outcome node and under the viewer, and is changed there.
   It is a step like any other and undone like one.
10. **A model taught from what a node gives.** "Teach a model" on an image
    output shows what the model would get on every picture, in three groups
    (taught with, asked afterwards, left out and why), then how far each picture
    is from what it learned. Keeping it adds the model as a node already wired
    to that output, and as a check of the outcome if wanted, in one step. A
    model whose input changed afterwards says so on its node.

The node library stays where the application has it, in the left sidebar, and
looks as it does there. The proposal adds one thing to it: with a node selected,
a row that can follow it shows in the graph what it would give there. A node is
taken from the library, carried and added as M9.25 has it (double-click or
Enter adds; the owner's word after trying the prototype, 2026-12-21); what the
proposal shows lies on top of that gesture and changes nothing of it.

## The Dataset Studio

Five tabs in the order of the work. Samples and Annotate are not redrawn by the
proposal and stay as they are; the prototype leaves them out because its
example dataset says what a part is, not where something is on it.

| Tab | What a person does there | What it replaces |
| --- | --- | --- |
| **Set up** | Three steps: the pictures, what a part can be, what is kept for the test. A dataset that cannot be labelled yet opens here, and Label sends back with the reason | Set up, moved from fourth place to first |
| **Label** | A grid and one picture large; a key says what it is. "Suggest labels" offers sources, each with a count of what it can suggest; suggestions sit on the pictures, are struck or taken one by one, and Enter accepts the rest as one step | Annotate for whole-picture classes, and all of Proposals |
| **Check** | A report that fills itself: findings as cards with their pictures and a fix; what was looked for and not found is folded | Quality |
| **Train** | "What should it learn?" as cards that say what the dataset allows and what is missing; what the model is taught with is an output of the open workflow; models with their steps of trust, from taught to released by a person | Train |
| **Evaluate** | An answer before a form: one sentence, the mistakes first as pictures with a way to where each is fixed, then the bounds of the workflow with every picture on them, to be pulled | Evaluate |

**No option is lost.** Every control of the application's Dataset Studio was
inventoried from `apps/desktop/src/lib/data` and `src/lib/train` and is one of
69 options described in `apps/desktop/prototypes/data/opt.svelte.ts`. They sit
in fifteen folded groups, each beside what it belongs to. A row says what is
set, opens in place to its controls, marks what differs from how it started and
takes it back in one press; any option is found by a word of its name, of a
field or of a choice. In the prototype they can be set and their buttons carry
nothing out. The specification's section 48 holds the design; the owner
tried it by hand (said on 2026-12-22).

## Decisions

Taken by the owner on 2026-12-21. All but the two on Label and the node library
were settled by taking the recommendation, on the owner's instruction; the
first four without the owner having tried the alternatives. The owner tried the
prototype by hand afterwards and asked for no change to them.

| Question | Decision | Why |
| --- | --- | --- |
| Is the graph live by default? | Yes, where the engine allows it and the last run was fast, within a budget of about half a second | A graph that shows nothing until Run is pressed is the first obstacle; the budget keeps a slow workflow from holding the hand |
| Are pictures on the nodes by default in a new workflow? | Yes | They are what makes the graph readable as an inspection; one choice turns them off |
| Is a change previewed by resting, or only while a key is held? | By resting, after about 150 ms | Leaving undoes it, so nothing is risked. A modifier key is the fallback if resting proves jumpy by hand |
| Is a muted node saved? | No: muting is a look. Taking the node out is an ordinary edit | A saved "disabled" state is a change of the workflow format with a migration, and a second meaning of "is in the workflow" for every reader of the file |
| Do suggestions stay inside Label? | Yes; no Proposals tab | The owner tried it in the prototype |
| Where is the node library? | Where it is: the left sidebar | The owner: it was at the right place |
| Which milestone, and where? | 9.4, after M9.25 and before M9.5 | The assistant of M9.5 uses the same operations; with them in the backend, what it proposes can be shown and judged like a change made by hand |
| Which keys? | `M` mutes, `B` shows before; both commands that can be changed | The application's command registry has no single letter in the graph, so nothing is taken away. "What moves this?" is a section of the properties without a key of its own, in the prototype too |
| What is built first? | The Dataset Studio's Set up, Label and Check, then the live graph | They answer what the owner named as wrong and need nothing new from the backend; the decisions the live graph waits for are written meanwhile |
| What does a new check of the outcome start as? | The dataset's one rejecting outcome; with none or several it is asked before the check is kept | A guess that is wrong changes what parts are called. The prototype always says "No → Bad" |
| How does a model sit in the workflow? | As the nodes its starter workflow has, and an ordinary node for its bound | The bound is then a setting like any other: pulled, swept, shown in Evaluate, with no node made for models alone |
| Several training items from one sample? | Not in milestone 9.4; the first thing after it | It needs labels per item, a question of annotation and partitions of its own |

## Rules it must keep

- **A preview is named a preview** and never counts as a result. Nodes with
  effects never run in one; the look stops there and says so (invariant 8).
- **It never holds the hand up.** What is under the hand comes first, then what
  is behind it, then the picture shown, then the others. A late answer for
  something else is dropped.
- **No answer is not a rejection.** A picture the workflow could not decide is
  counted apart from one it turned down (invariant 9).
- **Not reached is a result.** A picture on which nothing was found to cut out
  is shown in what a model would get, with the reason, and is not dropped: in
  the pcb1 result above 11 of 100 boards got no decision, and leaving such
  pictures out silently would make a model look better than it is.
- **What a workflow or a model said is a label only after a person accepted
  it.** Nothing in the proposal accepts by itself; a suggestion never replaces
  a label a person gave.
- **What is kept for the test is kept away** from teaching, from suggestions
  drawn from look-alikes, and from tuning by eye; a locked partition is for a
  final study.
- **A training number promotes no model.** Taught, tells them apart, in the
  workflow, tested on what was kept away, released by a person: each is its own
  step and none is taken for another.
- **A number that cannot be said is not said as 0**: a model taught with one
  picture says it cannot tell how far another good part would be.
- **Counts, not percentages**, for progress; and with eleven pictures the page
  says that one picture is nine points.
- **No new permanent panel or button.** The strip of pictures replaces the
  dataset tab below the graph, and the line is the state chip that exists.

## What the backend has and what it needs

Read in the code on 2026-12-21; nothing was run for it. By invariant 10 each
need exists headless, with a test, before the window uses it.

**It has:**

- `Session::preview` (`ov-session/src/preview.rs`): edits for this preview only
  (`changes: Vec<EditCommand>`), run values, five levels from drawing only to
  the whole workflow, a smaller picture, a time limit.
- The nodes a change can reach (`PatchSummary::affected`, `patch.rs`), and
  `Session::check_patch`, which cannot change the session.
- What can follow a node and where a node fits into a connection
  (`candidates.rs`, `insertion.rs`: `insertion_offer`, `followers`).
- Experiments with their comparison, the search service, recordings.
- Rules that turn the outputs of a workflow into annotations, and studies with
  their metrics (`ov_eval::service`).

**It needs:**

| # | Need | For | What is there today |
| --- | --- | --- | --- |
| 1 | The difference of two runs per node output: same or changed, with both values | States "changed" and "same", the line, `B` | The experiment comparison, for workflow outputs only |
| 2 | The previous run kept for one step, with its pictures | `B`, "was" | Not kept |
| 3 | A preview limited to chosen nodes | Sweeps that run only up to the output they read | The engine can (`RunOptions::target`); a preview request cannot ask for it |
| 4 | A second lane for background evaluation | Sweeps and the other pictures, without the hand cancelling them | A later preview stops the one before |
| 5 | A sweep: one setting, a list of values, one output read | "What moves this?" | Parameter sweeps of training and the search service; neither reads one node output of an open workflow |
| 6 | The open workflow, with its unsaved changes, run over a dataset, any node output readable per sample, kept by content | The strip, the line over the dataset, Evaluate without a form | `Session::begin_batch` runs the open document over the simple list and reads the declared verdict or outcome, every sample anew each time; studies take a workflow by path |
| 7 | One dataset in the editor: the list under the graph and the annotated dataset as one thing | Labels beside results, the test kept away | Two systems |
| 8 | A way to say what an output means for a class, in the workflow format or beside it | The outcome's checks, judging, suggesting | `OutputRule` for a declared output, given with a proposal or kept in a study; an outcome is a published text that names one, written as an expression |
| 9 | The reconnections that keep a graph valid without a node, or the reason there are none | Muting | Nothing; the engine has no bypass |
| 10 | Training data made from a node output, with partitions inherited from the sample and annotations carried along | Teaching from an output | `Fit` on the sample's picture; a preprocessing workflow can be named and is not carried out |
| 11 | A model that records which steps came before its input | "Taught before" on the node | Not recorded |

Need 8 touches the workflow format or adds a file beside it, and need 9 the
engine; both want an ADR before anything is built. The outcome node of the
prototype would be a structured operation or a registered node with a derived
definition; which, is not worked out. Shapes drawn on what a node gives and
stored on the original picture need the way back through each step; for
lens-corrected pictures that link is lost today.

## What the prototype showed, and what it does not

On the example dataset (eleven rendered plates), with the page's stand-ins:

- From the plate cut out and turned upright, a model taught with the two good
  pictures tells the others apart; from the whole picture it cannot, because the
  plate lies differently each time. As a check of the outcome it takes the
  dataset from 4 to 9 of 11 right.
- Muting Smooth changes nothing on any of the eleven pictures.
- The margin is thin (a good part it had not seen at most 8, every other
  picture 12 and more), and the page says so.

It does not show: how long anything takes in OpenVision; a dataset of more than
eleven pictures, where the other pictures cannot all follow a change; a workflow
with effects, state, subgraphs or loops; shapes and annotation; any training.
The cost of previews over many pictures is not measured: a workflow near half a
second per picture needs a pinned few rather than all.

## Open

- Large datasets: which pictures follow a change at once, and how the rest is
  said to be waiting.
- Samples and Annotate, and suggestions with shapes.
- "Which class a part is" and "where on the part something is" in Train.
- A study that is kept, thresholds with costs, robustness and optimization in
  Evaluate: today lines only.

These are open in the design, not as decisions: the specification makes each of
them work of the milestone.

## Order to build

As first proposed, below. The owner's decision changed it: the Dataset Studio's
Set up, Label and Check come first, and the order that holds is the
[specification's](../specifications/m9.4-live-workflow-and-dataset.md#54-increments).

1. Run difference, the previous run kept, the line and the states, for one
   picture (needs 1, 2).
2. Previews of edits in the window: a wire over a port, a node into a wire, the
   list of nodes that fit; pictures on the nodes; live by default within the
   budget (needs 3, 4 for the queue).
3. The open workflow over a dataset, the strip with labels, the line over the
   dataset (needs 6, 7).
4. The outcome's checks and labels from the graph (need 8).
5. "What moves this?" and muting (needs 5, 9).
6. Teaching from an output (needs 10, 11).
7. The Dataset Studio's tabs, beginning with Set up first and Label with
   suggestions. They need little that is new from the backend; a suggestion
   from the open workflow with its unsaved changes is need 6.

## The questions of a review

- **What is the person trying to do, and in how many steps?** See what a change
  does before making it: none beyond the change itself. Say what a part is: one
  key. Teach a model from an output: three presses.
- **What is visible that the task does not need?** The three densities exist for
  that; everything else is folded beside what it belongs to and says what is set.
- **Does it behave like the same thing elsewhere?** One line, one outline for
  "changed", one way of keeping and undoing throughout.
- **While it waits, when it fails, when it is cancelled?** Waiting is faded and
  counted in pictures; a failure is said at the node, also for a preview
  ("Would fail"); teaching has Stop and gives no model a number when stopped.
- **What is lost on going away and coming back?** In the prototype the two
  pages share one state. In the application: not designed.
- **Without a mouse, without colour, without motion?** Every state has an
  outline or a word; keys exist for the main gestures. Dragging a wire or a
  node by keyboard is not designed, and reduced motion was not tried.
- **Can an extension take part?** The proposal adds no code per node type; the
  outcome node is the open point (see above).
