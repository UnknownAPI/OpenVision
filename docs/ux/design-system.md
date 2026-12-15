# Design system

What exists is said as existing; everything else is planned for M9.25 and not
implemented.

## Today

`apps/desktop/src/app.css` holds the tokens the application uses, light and dark; which
of the two is shown follows the system until one is chosen in the file menu.

- **Colour.** Neutral grounds with a trace of blue, one accent, and green, amber and red
  only where an outcome or a problem is said. `background` is the ground, `panel` a sheet
  on it, `field` what can be filled in, `accent` what the pointer is over, `chosen` what is
  selected. `border` is a hint of a line inside a sheet; between sheets there is none.
- **Corners** 6, 8, 12 and 18 px: small parts, fields and buttons, nodes and menus, sheets.
- **Depth** by the ground first, then `shadow-small` (a node, the chosen tab) and
  `shadow-sheet` (a panel, a menu).
- **Motion** for a press, a menu and a panel; none when the system asks for less.
- **Classes** for what returns: `ov-sheet`, `ov-float`, `ov-pick` (tabs), `ov-key`,
  `ov-section`, `ov-select`.

Contrast of text on the grounds, computed from the tokens (lowest of background, panel,
card, muted, popover; 4.5 is the least for this size, WCAG 2 AA):

| | Light | Dark |
| --- | --- | --- |
| Text / second | 14.4 / 6.0 | 12.1 / 6.0 |
| Accent as text | 5.3 | 6.0 |
| Good / warning / bad | 5.4 / 4.8 / 5.3 | 7.3 / 7.9 / 5.6 |
| Text on the main button | 5.9 | 7.7 |

Not there yet: tokens for type and spacing (the sizes are written into the components;
the smallest is 11 px).

## Approved, in the prototypes

`apps/desktop/prototypes/tokens.css`. The owner approved the look on 2026-12-14; colours,
corners and depth of the application follow it, type and spacing not yet.

| | Proposal |
| --- | --- |
| Colour | Neutral grounds with a trace of blue; **one** accent, for what is chosen and the main action. Green, amber and red appear only where an outcome or a problem is said, and never without a word or a sign beside them |
| Grounds | application, canvas, surface, second surface, raised; depth by ground first, by shadow only for what floats or is held |
| Type | 11, 12, 13 and 16 px; nothing smaller. Geist, and Geist Mono for identifiers, values and code, on every platform and shipped with the application; figures of equal width |
| Corners | 6 and 8 px for what is pressed or filled in, 12 for nodes and small sheets, 18 for panels and documents |
| Lines | none between panes and around fields; a sheet is told from the ground by its light and a soft shadow |
| Row | 28 px |
| Scrolling | what scrolls fades out over 32 px at an edge past which more is hidden, and is sharp where nothing more comes; borders and the scroll bar stay sharp. One mechanism for the whole window (`shell/fade.ts`), no component asks for it; fields that are written in keep their own look, and a component that must not fade says `data-no-fade`. Its cost was measured in the page: over 11 s of panning, dragging and zooming 1000 nodes all mutation observers together took 4 ms and the fade asked for 18 computed styles |
| Motion | seven durations of 80 to 220 ms, two curves; nothing for what follows the pointer |

Contrast, computed from the tokens (text on its ground, lowest of five grounds):

| | Light | Dark |
| --- | --- | --- |
| Text / second / third | 14.0 / 6.9 / 4.7 | 12.6 / 7.5 / 5.0 |
| Accent as text | 5.2 | 6.3 |
| Good / warning / bad as text | 5.3 / 4.6 / 5.2 | 7.6 / 8.5 / 5.6 |
| Text on the main button | 5.9 | 7.7 |

4.5 is the least for text of this size (WCAG 2, AA). Disabled text and lines are
not in the table.

## Planned

**Colour** (section 12 of the specification): application, workspace and canvas
background; primary, secondary and elevated surface; hover, active and selected
surface; border and divider; primary, secondary, muted and disabled text; one
accent; focus; success, warning, error, information. Outcomes keep the colours
the application defines ([../datasets.md](../datasets.md#outcomes)).

**Type and numbers** (13): sizes, weights and line heights as tokens; tabular
figures; one way to show units, precision, missing, undefined and invalid
values. The exact value stays available.

**Density and scaling** (14): comfortable and compact; both themes with equal
care; contrast measured, not assumed.

## Controls

Nothing in the window is drawn by the browser. A native element may stay underneath, for its
keyboard, its name and its value; what is seen is ours. `components/ui/native.test.ts` refuses
the native ones in the code. What belongs to the operating system stays its own: choosing
files and folders, permissions, the frame of the window.

| For | Use | Not |
| --- | --- | --- |
| Two or three fixed options | `ov-pick` (segmented) | a list |
| One of several | `Select` (type-ahead; a search from many on; groups; a second line from `title`) | `<select>` |
| One of one | nothing to choose: `Select` shows the value as text | a list with one entry |
| A known name or any text | `Suggest` | `<datalist>` |
| A number | `NumberField`: typed, pulled, arrows (Shift coarse, Alt fine), unit, limits, empty = default | `type="number"` |
| A value in a range one feels | `Slider` beside its number | `type="range"` |
| A colour | `ColorPicker`: area, hue, hex, RGB, HSV, palette, recent; Escape gives back what was | `type="color"` |
| A date | `DateField` | `type="date"` |
| Several words | `Tags` | commas in a text field |
| Yes or no before something is lost | `backend.confirm(question, { action, danger })`; the button says the action | *OK* |
| A hint | `title`; `shell/Tips.svelte` draws it | a bubble of one's own |
| A menu, a list, a small form at a place | `Popup`: top layer, turns at the edge of the window, Escape, focus back | `position: absolute` in a panel |
| Where one is, among places or views | `Switcher`: one button naming the current one; grouped list with hint, count and keys | a row of tabs that runs out of room |
| Something that follows every change | `Live`: a switch with a light; it turns while it works, says why when it cannot | a checkbox *On change* |

**Forms.** One setting is an `ov-row`: label, control. Rows that belong together are a
`Section` with a title, what is set in it at its right, and one sentence only where the title
does not suffice. What is set now and then is a `Section` that `folds`; folded, it still says
what is set. A value that is not the default has a blue point that leads back
(`ov-modified`); parameters of extensions go through `data/Parameters.svelte`, which does
this and finds and filters them. A long form ends in `ov-actions`: what will happen, or the one
thing that is missing, beside the button.

**A list one manages** (classes, metadata fields, inputs, variables) is a list with the name,
what matters and the number of uses; the definition opens for the chosen one. Values of a run
and the definition are different places.

**Values** are said exactly where they are edited and rounded only where they are read, with
the exact one in the hint. Default, modified, inherited, previewed and effective values are
told apart by a word, never by colour alone.

**Wording.** Professional English: a button names the action (*Apply split*), a label the thing
(*Validation*), an error what happened and what to do. Sentence case. Identifiers are shown as
they are, and only where one needs them. The usual term of the field, not a description of it:
*False acceptance rate*, not *defective parts accepted*.

## Placing a node

From the library to the graph (`graph/carry.svelte.ts`; places and distances in
`graph/propose.ts`, which knows nothing of the window):

1. The row answers to the press; the backend is asked what the node finds in the
   graph (`insertion_offer`), so that the answer is there when the hand moves.
2. After 4 pixels the row becomes the node, drawn by the node renderer in the size it
   will have, held where the row was taken. Only its transform is written, in the
   pointer event itself.
3. Once per picture, what a drop would do is found and drawn: lines of the edges around
   (caught at 7 pixels, held to 11), a free port it belongs to within 170 pixels, or a
   connection under it, which opens while the nodes after it make room. Alt: none of it.
4. Let go of: **one** change with the node, its connections and the places of those that
   made room (`apply_edits_moving`); one undo takes it all back. Escape, outside a graph, a
   lost pointer or window: nothing happened, and it goes back to its row.

Ports are judged by the compiler, never by their type names in the window. The same
without a hand: Enter in the search, a double click, the button of the row or *Add …* in
the list of everything put the node after the chosen one and connect it. `carry` is the
only thing that knows what is in the hand; what else can be carried goes through it.

A row of the library is one line: name, colour of what it gives. What it needs is told
when the pointer rests on it. Favourites and what was added last stand first; what only
builds or takes apart a structure stands last; a filter shows what can follow the chosen
node (`followers`).

What is said of a picture never moves it: the value under the pointer lies over the
picture, and one line of the pane is kept for the rest.

## Wires and finding one's way

A connection (`graph/wire.ts`, `graph/WireMenu.svelte`) is caught by a port within 24 pixels
of the hand at any zoom, and by the body of a node when one of its ports can be meant.

- **Let go of in empty space**, it offers what can go on from there (`Session::wire_ends`):
  chosen, the node stands where the connection ended and is connected, as one change.
- **At a port it does not fit**, it says so and offers the nodes that make it fit
  (`Session::conversions`), put between the two as one change. None is ever put there unasked:
  which measure of a picture is meant is a person's decision. A connection that would go round
  in a circle is named as that.
- **What belongs to a node** (*Shift F*, or beside the chosen node): what it reads and what
  reads it stays, the others step back (`Session::reach`).
- **In order** (`Session::arrangement`): what reads stands after what it reads, and nothing
  lies on anything. The nodes go there in one movement, and one undo takes it back. The
  workflow is the same; only its layout changes. Nothing is ever tidied unasked.
- **From far away** (below 45 %) a node is its name, in the size it had, and one with a
  problem has it in red.
- **Back and forth** (*Alt ←*, *Alt →*, the buttons at the side of a mouse) goes through
  documents, subgraphs, studios and nodes one was led to. It is the way one went, not what one
  did: it changes no document. *F4* goes from problem to problem.

**Arrangements of the window** have names (`shell/arrangements.svelte.ts`): five that are
always there, and up to twenty of one's own. Taking one changes which sheets are there and how
large, never what is open or chosen; *The window as it was before* takes it back. They are
found in the list of everything and belong to the person, not to a project.

**Keys** (`shell/keys.svelte.ts`, *Keys…* in the list of everything) are those of the command
until a person presses others for it. Only what differs is kept. Two commands never have the
same: whose keys they are is said before they are taken. Escape, Enter, Tab, Delete, the arrows
and the letters of the picture's tools are not given away. A hint names keys with `withKeys`,
never as text of its own.

**Density** (*More room around things*): every space and height of a panel is a multiple of
`--spacing`, which is 4 px, or 4.6 px with more room. Nodes keep their size, because layouts are
kept in pixels, and so do rows that are placed by their number (`data-exact`). A height is
written as a multiple, not as pixels.

## The picture

What belongs to the picture lies on it or beside it, and nothing moves it. One row names
the image; the tools float over the foot of the picture, outside the picture when it is
fitted; what is edited has a small card above them with its place in numbers. While the
hand draws or changes a value, all of this fades, and the size is said beside the hand.

- A list is one line per thing, with what is used at every glance: shown or not, colour,
  name. What is used now and then appears under the pointer and for the keyboard; how a
  layer is drawn folds out of its name.
- The pointer says what a press does: which way a corner goes, that an outline moves the
  whole, that an edge gives a new vertex.
- The annotation editor and the viewer have the same foot: tools on the left, what is
  seen on the right. Many tools of one kind are one button, the one used last.
- What is wrong with a shape is said while it is drawn, not after it was refused.
- The zoom is one rule in every view of a picture: a notch of the wheel is a fifth.

- Taking something away is one thing at a time, and the button says which: while corners
  are clicked the last corner; with a corner chosen that corner; otherwise the annotation.
  *Escape* only gives up, it removes nothing.
- A shape that would cross itself is not made and not applied; the reason stands beside the
  hand. Presses of an arrow are one change when they rest for 350 ms.

## Properties

One property is one line: name, value, and a sign for where the value comes from. Its
meaning, type, range and default open under its name. Code: `lib/properties`, derived from
the definition; there is none for a kind of node.

- What a person sets stands before what other nodes give; *Advanced* is folded; from nine
  properties on there is a field to find one; what is used all the time can be pinned for
  every node of the kind. How a node behaves in the editor is behind one button.
- A blue point says that a value differs from its default, and goes back to it.
- Numbers are pulled by the grip in their field, typed, or stepped with the arrows. The
  value is **in the hand** until it is let go of: the shape over the picture follows at
  once, the document does not change, and letting go is one change. After a run, and only for
  nodes that can simply be computed again, a preview shows what the value does. Typing
  computes nothing before it is applied.
- What a preview shows is called one until a run confirms it. *Before* and *With the change*
  over the picture change between it and the last run, at the same place and zoom, or both stand
  beside each other; an output says in small what it was. One who goes on changing sees the
  change again. Without a run there is nothing to compare with, and no switch.
- Several nodes: what they have in common, *mixed* where they differ, and what only some of
  them have. Changes are proposed with the number of nodes they reach, and applied together
  or not at all. A node that reads the value from elsewhere stays as it is, and it is said.
- A property that names a file offers the files of the project, and takes one that is
  dropped on it. A file in the hand is a file until it is over a graph; there it is the node
  that reads it. What comes from elsewhere (an input, a variable) is not replaced by a drop.
- The list of completions lies over what follows: nothing moves while one writes.

## Carrying things

One gesture for everything that is taken somewhere (`graph/carry.svelte.ts`): press, pull,
let go. What is in the hand is a reference, never a picture or data: a node, a file, a sample
(of a dataset, or as a study had it), a result (its node and port), a shape that was measured
or annotated.

- **A place says what it would do** before the hand lets go: *Debug with plate005 of study
  e0001*, *Show gray.image beside the other*, *Low reads count.count in every run*. One that
  takes nothing of the kind stays plain. Places are written down in `shell/drops.ts` and
  `properties/PropertyRow.svelte`; any element becomes one with `use:carry.takes`.
- **A reference, or a copy with Ctrl.** A result on a property is read from its node in every
  run; with *Ctrl* the value it has now is written down, if all of it is there.
- **A way there opens by itself.** Picked up in a studio, the place switch opens its list
  without a click; held for half a second over *Workflow*, or over the tab of another
  workflow, that is shown and the hand goes on. The row it was taken from may be gone by then.
- **A sample comes as the study had it** (`sample_inputs`): its values and variables, for the
  workflow of the study; for another workflow the picture only. What is not as it was is said.
  What the sample is known to be is never given to the workflow.
- **A shape is used as what it is** (`graph/forms.svelte.ts`). The backend names the values
  that are drawn as exactly the shape (`Session::shape_values`): a rectangle is also the polygon
  of its corners, a circle is no polygon. A property says in which frame the value will be; the
  pixels are those of the picture it was drawn on, and no scale is made up. On a sample it
  becomes a *proposal*, which a person confirms.
- **The same size is not the same place.** A shape goes to another picture only where something
  relates the two: the same acquisition, a crop or a change of size of it, a registered pose.
  Otherwise it is not refused in silence and not placed either: a sheet says what is missing and
  a person names what may be assumed (the same pixels, the whole picture in another size, the
  same frame). What was assumed is written down with the annotation.
- Putting it down is one change, or none of the document: what a workflow is run with belongs
  to the editor. Escape, a window that loses the focus and a place that takes nothing change
  nothing.
- **Never only by dragging**: a result of a study has *Run in the workflow* and *Debug*, a
  sample *Run*, a result its eye and its line of the watched, a property its list of sources, a
  shape *Use…*, which sets it aside until a property or a sample takes it.

Not between windows: a window of the system takes nothing from another one.

## The studios

Datasets, evaluation, training, models and calibration have the same build. Code:
`.ov-side`, `.ov-part`, `.ov-menu` in `app.css`, `data/More.svelte`, `data/Empty.svelte`.

- **On the left what there is, on the right the one thing that is looked at.** What is
  needed all the time stands above it as buttons; what is seldom done, and what deletes,
  is in the menu behind the three points.
- **A heading says what there is, also when its part is folded.** A calibration goes by
  steps; above them stands the one thing to do next. What speaks against a result is never
  folded away.
- **A number leads to what it is made of.** A metric, a cell of the confusions, a point of
  a plot, a trial, a time: a click shows the samples, the settings or the node behind it.
- **One way back.** What leads from one part of a dataset to another (a result to its sample, a
  finding to its samples, a chosen sample to the editor, what is missing to where it is made)
  remembers where one was, with its filter, its result and its side of the study. A button
  beside the parts leads back there; `Alt Left` does, too, through all parts of the window.
- **Going through what was shown together.** The samples listed beside a result, or chosen to
  be annotated next, are the ones the arrows go through in the editor.
- **What waits next** stands in one button above a dataset: the ten steps from pictures to the
  samples for the next round, with what is open in each. The service counts them
  (`ov train do … '{"op": "journey"}'`); the order is a recommendation and closes nothing.
- **Where nothing is yet** stands what it would be and the one button that leads there.
- What works on is said where it was begun: counted, never guessed. A percentage is only
  shown where the number of steps is known.

**Plots** (`panels/PlotView.svelte`): as wide as their place, one scale per plot, colours in
a fixed order that were checked for both themes and for colour blindness, a legend from two
series on. The wheel scrolls the page; with *Ctrl* it zooms, then a drag moves the plot.
The values are copied as a table. A line that can be moved says so and has the arrow keys.

**Timings** lie on one axis of time: when a node ran, how long it waited before, and the
stronger its bar, the more work of its own. A bar is never too thin to be seen, so the
numbers beside it count.

## Motion

Starting values from section 23, to be judged on real interactions and changed:

| Interaction | Duration |
| --- | --- |
| Direct manipulation by pointer | immediate, no easing |
| Hover, press | 60–100 ms |
| Picking an object up | 80–120 ms |
| Menu, popover | 100–140 ms |
| Placing a node | 100–160 ms |
| Unfolding properties | 120–180 ms |
| Panel | 150–220 ms |
| Workspace | 120–200 ms |
| Deliberate movement of the view | 180–280 ms |
| Automatic layout | 200–300 ms |

Rules: what follows the pointer is never eased. A transition can be interrupted
and goes on from where it is. Nothing waits for it, nothing queues behind it. The
meaning never depends on having seen it. With *reduced motion* it is replaced by
the end state, with the same feedback. Motion hides no slowness.

Nothing is drawn continuously for decoration: no pulsing, no glow, no moving
background, no animated wires.
