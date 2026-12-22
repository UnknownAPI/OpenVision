# Prototypes of M9.25

Pages to judge a direction with, not parts of the application: nothing in
`apps/desktop/src` uses them, and a service behind a button is missing unless
this page says otherwise. What was decided from them stands in
[docs/ux](../../../docs/ux/README.md).

```sh
pnpm prototypes          # http://localhost:1430
pnpm prototypes:build    # then pnpm prototypes:film <folder> records them
```

| Page | What it is for |
| --- | --- |
| `#/a`, `#/b`, `#/c` | Three ways to arrange the same work: workbench, canvas, stages |
| `#/tray` | Taking a node from the tray and putting it down, with what can be counted beside it |
| `#/live` | The live graph: pictures on the nodes, looking by resting, a value, a wire or a node in the hand shown with everything behind it (the list of nodes that fit, a node into a wire), one line that says what a change did, what moves an output, the example's dataset with its labels beside the results, an outcome whose checks are wires, each meaning a class of the dataset, a model taught from what a node gives, and a node muted to see the workflow without it |
| `#/data` | The Dataset Studio as five tabs that work on the labels, the workflow and the models of `#/live`: Set up first, Label with suggestions inside it, Check as a report that fills itself, Train, Evaluate |
| `#/motion` | Motions next to what was held against them |

`?theme=light` and `?still` after the page choose the theme and reduced motion.

**Real:** the workflow, its 35 nodes and their definitions, the eleven pictures,
and what OpenVision computed for each (`record.mjs`, with `ov run`). **Played:**
editing and undoing happen in the page (the application sends a command to the
session), *Run* shows the recorded results, the study that can be started is a
clock, and what cannot be opened says so. The times of nodes were recorded
while the computer had other work.

`#/live` is the exception: its pictures and their labels are the dataset of
the example (`examples/industrial-inspection/parts.ovdata.json`, rendered
plates with the outcome expected for each), but
what it shows for them is computed in the page by small stand-ins for ten nodes
(`live/engine.ts`), so that a value in the hand can be answered at once. Its
numbers and times are the page's, not OpenVision's. Its node library is in the left
sidebar, as in the application, and holds only the page's eight kinds; that a
row which can follow the selected node shows itself in the graph is the page's
addition. A node is taken from it and carried as in `#/a` and `#/tray`
(`live/carry.svelte.ts` is that gesture with the same distances and times,
against this page's graph): the node itself is in the hand, guides, a wire to a
port close by, a wire that opens at once, Alt and Esc. On top of it the page
shows the node as it would be, in an opened wire at once and beside a port
after a rest. A label changed in the page is not written to the dataset
file. Muting is a look and is kept nowhere; what stands in for a muted node is
decided in the page (what the node itself read of the same type), where the application would ask the backend. Its model is a stand-in too: it compares pixels and is taught in a
moment, so nothing it shows says how training in OpenVision behaves. It is a proposal:
[docs/ux/proposal-live-workflow.md](../../../docs/ux/proposal-live-workflow.md)
describes it with the owner's decisions of 2026-12-21 and what the backend
would need. Nothing of it is in the application, and `film.mjs` does not
drive it.

`#/data` is the same kind of page and shares everything with `#/live`: a
label accepted in one is the label the other is measured against, and a model
taught in one is in the list of the other. What was the Proposals tab is help
inside Label there, and stays there (the owner's decision, 2026-12-21). It holds
the dataset as far as the example has one: what a part is, not where something
is on it, so drawing shapes and the list of samples are not in it. Looking
alike, the split, the findings and the results are the page's stand-ins, and
nothing is written to a file. Every other option of the
application's Dataset Studio, 69 in all, is in a folded group beside what it
belongs to (`data/opt.svelte.ts` describes each once, taken from `src/lib/data`
and `src/lib/train` control by control; `Options.svelte`, `Fields.svelte` and
`Choice.svelte` draw them). A row says what is set, opens in place, marks what
differs and takes it back; "Find a setting" (Ctrl K) stands for the
application's command palette and opens any of them by a word. They can be set;
their buttons carry nothing out, and they are not part of the page's Undo.
`film.mjs` does not drive it either.

`film.mjs` drives the pages with a real pointer in a browser without a window
and checks what the gestures did: how many commands, what an undo takes back,
that Escape changes nothing.
