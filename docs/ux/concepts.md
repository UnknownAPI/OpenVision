# Three arrangements of the workbench

Three pages that work (`apps/desktop/prototypes`, `pnpm prototypes`), with a
real workflow of 35 nodes, eleven pictures and what OpenVision computed for them.
They are **prototypes and not the application**.

**The owner's answer, 2026-12-14:** A, but its side panel and its panes look too much like
VS Code; smoother, rounder corners as in Figma, fewer lines between panes. The
page `#/a` was made again for it, see [after the answer](#after-the-answer). The owner has
approved that look, with the row of subjects at the end of this page, on 2026-12-14. What follows up to there compares the first one.

| | A Workbench | B Canvas | C Stages |
| --- | --- | --- | --- |
| Idea | Documents beside each other, as in an editor of code | The graph is the desk; everything else lies on it and is put away | The work has stages: pictures, inspection, check, tune |
| Getting about | rail with three lists, tabs, *Find anything* | floating bar, *Find anything* | stages at the top, strip of pictures below |
| Resources | Project Explorer, all kinds in one tree | the same tree, when asked for | each stage shows the kinds it needs |
| Graph, pictures | beside each other, any division | picture is a sheet on the graph | picture left, graph right, fixed |
| Inspector | right, follows the selection, can be closed | a card over the graph | a card over the graph |
| Problems | a panel below, when asked for | a sheet | one line under the picture |
| Several documents | tabs, splits, docking | one at a time | one per stage |

## Counted

Window of 1440 × 900, nothing selected; the bar of the prototype and controls on
nodes are left out.

| | Today | A | B | C |
| --- | --- | --- | --- | --- |
| Controls in view | 62 | 42 | 19 | 27 |
| of these rows of content (files, pictures) | 6 | 14 | 0 | 11 |
| Width and height of the graph | 834 × 580 | 503 × 772 | 1440 × 872, half of it under sheets | 863 × 677 |

The prototypes do less than the application, so the counts favour them. They say
what the arrangement shows, not what the finished one will hold.

## Against the tasks of the [audit](audit.md#tasks-of-an-engineer)

| Task | A | B | C |
| --- | --- | --- | --- |
| Say why one part was rejected | status bar, problem: 2 clicks, node and picture side by side | verdict in the bar, 2 clicks; the sheet with the picture covers the node | **0 to 1 click: the reason stands under the picture** |
| Tune a setting on one detail | inspector, graph and picture stay in view | card near the node, **shortest way of the hand** | good, the picture is large |
| Add a node between two others | one gesture, one undo | one gesture; the tray covers part of the graph | one gesture |
| See what a change does to all pictures | study as a tab beside the graph | a sheet over the graph | stage *Check*: whole window, the graph is gone |
| From a wrong sample to the rule | **click in the study; graph and picture beside it** | click; sheets pile up | click; changes the stage |
| Use a calibration | open beside, drag it onto the input (not in the prototype) | sheet | another stage |
| Compare two workflows, two pictures | **any two documents** | no | no |
| Project with hundreds of files | tree with filter, and find | find | a stage filters, but hides the rest |
| What comes later (extension editors, assistant, several cameras) | another document or another list in the rail | another sheet on a full desk | needs a stage, or fits nowhere |

## What speaks against each

- **A** shows most at once. With the list, two editors and the inspector open the
  graph is narrower than today; one key has to put the sides away. It asks for
  the largest change: the window holds one document today.
- **B** is the calmest and the worst with two things at a time. In the film the
  picture's sheet lies on the node that is being worked on.
- **C** leads a beginner best and decides too much: engineers go back and forth between
  stages all day, and what is in no stage has no place.

## Recommendation

**A, with two things of the others.**

- From C: the strip of pictures with their outcomes as a list of the rail that can
  also lie below, and the reason of a rejection directly under the picture.
- From B: the inspector appears with a selection and goes with it; tools float over
  the picture; *only this one* gives any document the whole window.

A is the only one in which every task of the list can be done without losing
another place, and in which what comes later needs no new idea. Its weakness, too
much at once, can be dealt with by what is open at the start; the weaknesses of B
and C are in their idea.

Not decided by this, and asked again at a later checkpoint: what a new person sees
first, the look of nodes, icons or words in the rail.

## After the answer

What changed in A (`apps/desktop/prototypes/shells/A.svelte`); its order of things
(documents beside each other, one panel, one inspector) did not.

| First version | Now |
| --- | --- |
| Rail of three signs and a side bar | one panel, its subjects in one row at its top ([below](#the-subjects-of-the-panel)); it can be put away |
| Panes divided by lines | the graph is the ground and goes on under everything; panels and other documents lie on it as sheets with round corners (18 px), without a line |
| Tabs underlined in a strip across the window | round tabs in the piece they belong to |
| Bar at the top, bar at the bottom | neither: *Run* stands over the properties, one small bar of tools below |
| Panel for problems across the window | a sheet as high as what it holds |
| Fields and buttons with an outline | filled, without one |
| Nodes with an outline and a line under the title | a round sheet without either |

What lies under a panel is not the canvas for the hand: a node let go over it is
not added, and going to a node brings it to the middle of what can be seen. Both are
checked by `film.mjs`.

The price: the panels cover a part of the graph, and a node can lie half under one.
Putting the panels away gives the whole window.

### The subjects of the panel

The owner found the second version "much better", except that three words side by side
leave no place for more (Git, debugging and whatever comes). That part was made
again (`prototypes/shared/Views.svelte`):

- The subject shown has its sign and its name, the others their sign. A name never
  has to fit beside seven others.
- As many stand in the row as the panel is wide. All of them are in one list behind
  the last sign, with name, shortcut and a pin that keeps one in the row.
- What is chosen from the list takes the last place, so what is shown is always seen.
- A dot says that something is new there, on the list too when it stands only there.
- A subject more is one entry of a list, no new place in the window.

The price: the signs have to be learned; pointing at one says its name, and the list has
them all. The order cannot be changed by hand yet. Git, Debug, Checks, Recordings and
Extensions are examples to show eight of them. None is decided, and what they would
hold is not drawn. The owner approved it on 2026-12-14, and it is in the application
(`src/lib/shell`), where it has the two subjects there are: *Workflow* and *Nodes*, and
what an extension of the interface adds to the area `left`.
