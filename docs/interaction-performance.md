# How the window follows the hand

What the editor does between a movement of the mouse and the picture on the
screen, how that is measured, and what is not good enough yet. How long
workflows take is in [performance.md](performance.md).

## How it is measured

`apps/desktop/e2e/interaction.mjs` moves a real mouse pointer through the
desktop application in CI (Windows): graphs of 50, 100, 500 and 1000 nodes, a
picture of 12 megapixels, a region over it, a mask, a dataset of 2000 samples,
panels, and the same while a workflow computes. For every phase it keeps

- the **latency**: from a pointer event's own time to the end of the frame that
  followed it. What the compositor and the screen take after that is not in it;
- the **time between frames**, and how many were late (over 1.5 times the usual);
- tasks that blocked the window for over 50 ms, and the time in scripts, style
  and layout;

as 50th, 95th and 99th percentile. Each phase also checks that the result is
right: the node is where it was dropped, one stroke is one change and one undo.
The numbers are in `interaction.json` of the CI artefact `e2e-screenshots`, with
the machine.

`cargo run --release -p ov-cli --example editor_bench` measures what the backend
answers with, without a window.

**What these numbers are not.** The runner is a virtual machine with two to four
processors and no graphics card, and the application is a debug build around the
production frontend. A desk computer with a graphics card will differ, in both
directions. Nobody has measured this on one yet: local runs of the window were
ruled out during M9, and a person has to judge whether it *feels* smooth.

## What was found, and what was done

| Found | Done |
| --- | --- |
| Every answer of the backend replaced the whole document, so one moved node redrew all of them | Answers are shared with what was shown before, part by part (`src/lib/share.ts`); an unchanged node stays the same object and is not drawn again |
| Nodes outside the view were in the page | Above 150 nodes only those in view are; searching and selecting still see all of them |
| An answer arriving during a drag put the node back for a moment | What is in the hand stays there until it is dropped |
| An answer about the layout that arrived after another file was opened brought the closed one back | All that replaces the document goes through one queue, and what was meant for a closed document is dropped |

Transient and authoritative state are apart: a drag, a region in the hand, a
brush stroke and a slider change only the window. When the hand lets go, one
command is sent, which is one undo step.

## Numbers

Latency in ms, 50th / 95th / 99th percentile, on the CI runner; before is commit
`523edc3`, after is `0d9fb0b`.

| Nodes | Gesture | Before | Late frames | After | Late frames |
| --- | --- | --- | --- | --- | --- |
| 50 | move the view | 10.4 / 12.5 / 17.3 | 0 | 10.2 / 12.1 / 19.2 | 0 |
| 50 | zoom | 21.4 / 23.8 / 35.6 | 0 | 53.5 / 68.2 / 70.4 | 0 |
| 50 | drag a node | 10.6 / 11.9 / 38.7 | – | 10.4 / 12.3 / 40.7 | 1 |
| 100 | move the view | 10.5 / 12.3 / 17.1 | – | 10.9 / 24 / 25 | 0 |
| 100 | zoom | 37.8 / 39.7 / 51.5 | – | 67 / 68.8 / 69.6 | 0 |
| 100 | drag a node | 10.7 / 12.1 / 23.3 | – | 10.3 / 13.9 / 24 | 0 |
| 500 | move the view | 23.8 / 37.6 / 45.1 | 3 | 10.3 / 22.5 / 26.2 | 0 |
| 500 | zoom | 53.1 / 54.1 / 54.4 | – | 51.4 / 56.1 / 68.5 | 0 |
| 500 | drag a node | 26.2 / 27.5 / 36.6 | – | 10.7 / 23.3 / 37.4 | 0 |
| 1000 | move the view | 33 / 54.9 / 63.3 | 122 | 12.1 / 24.5 / 29 | 0 |
| 1000 | zoom | 68.7 / 70.9 / 72 | – | 52.3 / 68.9 / 72.5 | 0 |
| 1000 | drag a node | 41.4 / 43.8 / 57.4 | – | 25.3 / 29.5 / 47.8 | 1 |
| 1000 | select a node | 10.6 / 18 / 18 | – | 14.1 / 27.3 / 27.3 | 0 |
| 1000 | move a panel's edge | 33.7 / 50.8 / 59.4 | 118 | 11.5 / 24.2 / 24.9 | 0 |

Turning the mouse wheel takes about as long in a graph of 50 nodes as in one of
1000, before and after, and in the image viewer, with some 20 ms of scripts for
the whole phase: most of it passes in the browser before the application hears
of the turn. The values differ from run to run more than by what was changed.

The backend answers a moved node in 0.24 ms (50 nodes) to 6 ms (1000 nodes) with
0.3 MB of JSON, measured with `editor_bench` on the development computer.

What else was measured, on commit `5e5a4f0`; there is no "before" for it, as the
scenario did not get that far on an older build:

| Phase | Latency | Late frames |
| --- | --- | --- |
| Picture of 12 megapixels: zoom | 37.8 / 41.1 / 47.8 | 0 |
| Picture of 12 megapixels: move | 10.4 / 11.6 / 15.5 | 0 |
| Move a region over it | 10.2 / 11.4 / 31.4 | 0 |
| Zoom a graph of 41 nodes, nothing running | 37.3 / 39.3 / 41.4 | 0 |
| The same while a workflow computes | 37.5 / 38.7 / 38.9 | 0 |
| Drag a node, nothing running | 10.6 / 12.1 / 21.8 | 0 |
| The same while a workflow computes | 10.6 / 13.6 / 15.6 | 0 |
| Drag a node from the library | 8.7 / 15.3 / 26.1 | 0 |
| Paint a mask | 10.7 / 12 / 18.8 | 0 |
| Scroll 2000 samples as fast as can be | 29.6 / 57.9 / 61.9 | 26 |

A workflow that computes does not slow the window: it runs in another thread and
the window asks for its progress.

### What is not good enough

- **Scrolling a large dataset** at 400 pixels per turn of the wheel draws 26
  pictures late: every card that comes into view is made new and asks for its
  thumbnail. Cards that are used again, and thumbnails asked for when the list slows
  down, are the way out; neither was done.

- At 1000 nodes one drag in twenty still follows after more than 29 ms, which is
  two pictures at 60 per second. The backend answers with the whole document;
  an answer with only what changed would be the next step, if a measurement on a
  desk computer asks for it.
- A graph of 1000 nodes takes half a second to open.
- Above 150 nodes what is outside the view is not in the page, so the browser's
  own search does not find it; the editor's does.

## Dragging from the node library

The library uses the browser's own dragging (`draggable`). That decides what is
possible with it:

- the picture under the pointer is made once, by the browser, when the drag
  begins: it cannot turn into a node, snap to a port or show what fits;
- what is dragged is only readable at the drop. `dnd.svelte.ts` therefore keeps
  it, with the place over the canvas, once per frame and apart from the
  document, until the hand lets go;
- there is no pointer capture, so leaving the window ends it differently on every
  system;
- it does not work with touch, and not from the keyboard (the library's button
  *Add to the workflow* does).

M9 measures it (the phase *drag a node from the library*, the first graphical
test of it) and prepares the state. It does **not** change how it looks or feels:
a preview that is the node, ports that attract, and the movement in between are
for M9.25 and will need pointer events instead of the browser's dragging.
