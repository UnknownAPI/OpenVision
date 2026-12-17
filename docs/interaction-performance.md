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

The same on `46a2892` (CI run 49245381009, before the window was changed), with the
control phase: turns of the wheel over a place where nobody does anything with them.

| Phase | Latency, 50th / 95th | Late frames |
| --- | --- | --- |
| **Turns of the wheel nobody uses** | 51.2 / 53.1 | 0 |
| Zoom a graph of 50 nodes | 67.9 / 70.2 | 0 |
| of 100, 500 and 1000 nodes | 52.2 / 53.7, 52.2 / 61.3, 52.6 / 61.5 | 0 |
| of 41 nodes, nothing running | 53.1 / 54.6 | 0 |
| Scroll 2000 samples as fast as can be | 25.3 / 44.9 | **0** of 222 |

A workflow that computes does not slow the window: it runs in another thread and
the window asks for its progress.

### Six runs of one commit

Recordings run 49896986015 on `0b30a88` (CI runner, debug application, production
frontend) ran `interaction.mjs` six times; all six passed. Per phase: the median of
the six runs' 50th percentiles, the median of their 95th percentiles with the lowest
and highest run, the median of their 99th percentiles, and late frames (above 50 ms)
as median with lowest and highest run. Latency in ms from the input event to the
frame after it; "open" and "switch" are the time until the window shows the result.
Choosing a node (`select`, `add to the choice`) is a click, not a movement: it is
timed by the scenario from the press until the properties show the node, or the bar
has the tools for several, and includes the DevTools round trips; the table gives the
median of the six runs' medians and of their slowest click. Every run is counted;
none is left out. Raw files: `repeated/interaction-1.json` to `-6.json` of that run.

| Phase | Runs | p50 | p95 (lowest–highest run) | p99 | Late frames (lowest–highest) |
| --- | --- | --- | --- | --- | --- |
| control: turns of the wheel nobody uses | 6 | 21.5 | 22.4 (22.2–23.1) | 23.2 | 0 (0–0) |
| 50 nodes: open | 6 | 11.5 ms (11–13) | | | |
| 50 nodes: pan | 6 | 10.2 | 12.1 (11.6–12.3) | 17 | 0 (0–0) |
| 50 nodes: zoom | 6 | 21.8 | 23 (22.7–23.1) | 24.8 | 0 (0–0) |
| 50 nodes: drag a node | 6 | 10.3 | 12 (11.9–12.3) | 53.1 | 0 (0–0) |
| 50 nodes: draw a wire | 6 | 10.5 | 17.1 (13–23.7) | 34.8 | 0 (0–0) |
| 50 nodes: select (press to shown) | 6 | 19.3 (15.4–23.9) | max 21.7 (19.5–24.9) | | |
| 50 nodes: add to the choice (press to shown) | 6 | 26.2 (25–28.7) | max 26.2 (25–28.7) | | |
| 100 nodes: open | 6 | 213.5 ms (204–242) | | | |
| 100 nodes: pan | 6 | 10.3 | 12.3 (12–12.4) | 18.5 | 0 (0–0) |
| 100 nodes: zoom | 6 | 37.6 | 39.3 (38.9–54.5) | 40.9 | 0 (0–0) |
| 100 nodes: drag a node | 6 | 10.5 | 12.1 (11.6–12.5) | 18.5 | 0 (0–0) |
| 100 nodes: draw a wire | 6 | 11.1 | 24 (14–25.4) | 47.4 | 0 (0–1) |
| 100 nodes: select (press to shown) | 6 | 20.9 (15.3–23.2) | max 22.6 (19.8–24.1) | | |
| 100 nodes: add to the choice (press to shown) | 6 | 23.4 (20.6–25.5) | max 23.4 (20.6–25.5) | | |
| 500 nodes: open | 6 | 613.5 ms (586–633) | | | |
| 500 nodes: pan | 6 | 10.4 | 12.8 (12.3–13.1) | 18.6 | 0 (0–0) |
| 500 nodes: zoom | 6 | 37.8 | 48.2 (46.8–63.4) | 50.4 | 0 (0–0) |
| 500 nodes: drag a node | 6 | 10.4 | 12.1 (11.8–12.4) | 20.4 | 0 (0–1) |
| 500 nodes: draw a wire | 6 | 10.5 | 13.1 (12.5–14) | 31.9 | 0 (0–0) |
| 500 nodes: select (press to shown) | 6 | 24.1 (21.6–26) | max 24.9 (22.1–26.6) | | |
| 500 nodes: add to the choice (press to shown) | 6 | 18.7 (14.7–24.6) | max 18.7 (14.7–24.6) | | |
| 1000 nodes: open | 6 | 941.5 ms (919–1007) | | | |
| 1000 nodes: pan | 6 | 10.4 | 12.7 (11.9–14.4) | 27.2 | 0 (0–0) |
| 1000 nodes: zoom | 6 | 37.9 | 48 (47.2–49.9) | 49.1 | 0 (0–0) |
| 1000 nodes: drag a node | 6 | 10.5 | 12.7 (11.9–14.2) | 25.6 | 0 (0–1) |
| 1000 nodes: draw a wire | 6 | 10.6 | 12.3 (12.1–13.2) | 28.2 | 0 (0–0) |
| 1000 nodes: select (press to shown) | 6 | 27.5 (26.5–32.1) | max 28.8 (27.2–36) | | |
| 1000 nodes: add to the choice (press to shown) | 6 | 21 (14.8–27.9) | max 21 (14.8–27.9) | | |
| 1000 nodes: resize a panel | 6 | 24.5 | 34.2 (27.7–35.9) | 40.5 | 0 (0–1) |
| 50 nodes: drag a node from the library | 6 | 10.3 | 12 (11.5–12.3) | 46.6 | 1 (0–1) |
| 1000 nodes: drag a node from the library | 6 | 10.6 | 19.1 (16.8–20.2) | 76.4 | 2 (2–3) |
| image of 12 MP: zoom | 6 | 37.6 | 39 (38.8–39.5) | 39.5 | 0 (0–0) |
| image of 12 MP: pan | 6 | 10.4 | 11.7 (11.4–11.9) | 14.6 | 0 (0–0) |
| image of 12 MP: move a region | 6 | 10.1 | 11.6 (11.3–11.8) | 31.6 | 0 (0–0) |
| idle, 41 nodes: pan | 6 | 10.4 | 11.8 (11.4–12.3) | 16.8 | 0 (0–0) |
| idle, 41 nodes: zoom | 6 | 37.4 | 38.9 (38.3–54.8) | 40.2 | 0 (0–0) |
| idle, 41 nodes: drag a node | 6 | 10.6 | 11.6 (11.5–12) | 15.1 | 0 (0–0) |
| computing, 41 nodes: zoom | 6 | 37.4 | 50.1 (39.5–57.2) | 50.4 | 0 (0–0) |
| computing, 41 nodes: drag a node | 6 | 10.5 | 12.1 (11.7–12.5) | 30.7 | 0 (0–0) |
| computing, 41 nodes: drag a node from the library | 6 | 10.4 | 12.9 (11.9–13.4) | 45.3 | 1 (0–3) |
| switch to the dataset | 6 | 216 ms (203–239) | | | |
| 2000 samples: scroll | 6 | 43.5 | 53 (49.9–56) | 56.8 | 0.5 (0–1) |
| paint a mask | 6 | 10.5 | 11.4 (11–12.2) | 18.4 | 0 (0–0) |

Between runs of the same commit the 95th percentile of one phase varies by up to a
factor of 1.4 (zoom at 500 nodes: 46.8 to 63.4 ms); differences smaller than that
between two commits say nothing. Turns of the wheel cost the same at 50 and 1000
nodes as over a place that does nothing with them, plus one frame for the zoom
itself. Dragging a node from the library over 1000 nodes has 2 to 3 late frames in
every run; this is the one phase with late frames in every run.

### What is not good enough

- **On a desk computer nothing of this is measured**: all of it is a CI machine
  without a graphics card.
- At 1000 nodes one drag in twenty still follows after more than 29 ms, which is
  two pictures at 60 per second. The backend answers with the whole document;
  an answer with only what changed would be the next step, if a measurement on a
  desk computer asks for it.
- Resizing a panel beside 1000 nodes had 9 to 47 late frames in three recorded runs
  (CI, `6783dbd`, `27e978a`, `04d02a4`), with about 670 ms of scripts. Cause, found
  with the profiler in the bench page: the viewport that keeps the graph still was
  stored at every frame, and every answer was the whole document. Since `7641de4` it
  is stored once when the panel stops; to be measured again in CI.
- Between those three runs the 95th percentiles of the same phases differ by up to
  a factor of two in both directions, also in phases nothing touched (the image
  viewer): one run says nothing about a regression of a few milliseconds.
- A graph of 1000 nodes takes between 0.8 and 1.1 s to open.
- Above 150 nodes what is outside the view is not in the page, so the browser's
  own search does not find it; the editor's does.

## Finding causes: components alone in a page

`pnpm bench:build && pnpm bench` (`apps/desktop/bench`) mounts components of the
application in a browser without a window, with answers of the test backend, and
turns the wheel over them. It is **not** the application and its numbers never
stand for it: it says *why* something is slow, because one thing can be changed
at a time (`--try` runs a line of script first).

The answers are made up: a thumbnail takes 2 ms and one is made after the other.

### Scrolling 2000 samples

| Cause | How it was found | Done |
| --- | --- | --- |
| The list that scrolls had no ground of its own, so the browser painted all of it again for every turn of the wheel | the lateness was one picture per turn at any processor speed; hiding texts or pictures changed nothing, an opaque ground took it to 0 | an opaque ground on the list |
| Every thumbnail asked for was made, in the order asked, also of cards long gone | 1337 asked for in one fling; the ones in view came last | the last asked for comes first, and what nobody looks at any more is not made |
| A thumbnail that was there already still took a turn to appear | read in the code | it is shown at once |
| Every card that came into view was made new | 4300 elements made in one fling | cards are used again (3100 to 3300 elements: the picture itself is still a new one) |

Both versions measured in turn, three times three rounds each, on the
development computer on battery (raw: `apps/desktop/bench/results`); range of
the three medians:

| Phase | | Before | After |
| --- | --- | --- | --- |
| As one reads (120 px per turn) | late pictures | 52–60 | 0 |
| | latency, median | 33.8–38.7 ms | 30.3–32 ms |
| As fast as can be (400 px per turn) | late pictures | 70–71 | 0–1 |
| | latency, median | 51.1–52.2 ms | 34.7–35.5 ms |
| | the pictures in view are there after | 8.9 s | 0.2–0.3 s |
| | thumbnails asked for | 1337 | 492–526 |
| | cards in view without their picture, mean | 94–95 % | 57–60 % |

While one flings through the list, more than half of the cards in view still
have no picture yet: 2000 pictures cannot be made in two seconds at this pace.

### Zooming a small graph

M9 noted 21 ms before and 53 ms after for 50 nodes, which looks like a
regression. What speaks against one in the drawing of the graph: for 1000 nodes the same
comparison went the other way (69 to 52), the values lie one picture apart, and
in the bench

| What the wheel turns over | Latency, median | Late |
| --- | --- | --- |
| nothing at all | 27 ms | 0 |
| a graph of 50 nodes | 37 ms | 0 |
| the same with all nodes hidden | 37 ms | 0 |
| a graph of 500 nodes | 39 ms | 0 |

(4 rounds, development computer on battery.) Hiding the nodes, their shadows or
the ground, or giving the view a layer of its own, changes nothing. About 10 ms
are the application's, the rest is there without it. `interaction.mjs` has the
same control phase, and in the application it says the same: a turn nobody uses takes
51 ms, zooming 52 or 53 in four of five graphs and 68 (one picture more) in the one of
50 nodes. So the 53 ms noted in M9 are what this machine needs for any turn of the
wheel; the 21 ms before were not reached again by anything, not even by doing nothing.

### The window as sheets

The graph goes on under round sheets with soft shadows since 2026-12-14. Whether that
costs something while zooming, in the bench, old and new window in turns
(raw: `bench/results/window-*.json`), 5 rounds each, processor slowed down four times:

| | Latency, median, before | after | Late pictures before | after |
| --- | --- | --- | --- | --- |
| 50 nodes | 118, 73 ms | 58, 54 ms | 76, 43 | 25, 22 |
| 500 nodes | 72, 97 ms | 66, 68 ms | 37, 60 | 20, 38 |

No sign that it is slower. It is **not** said to be faster: the graph's place has another
size and shows other nodes, the two runs of the old window lie far apart, and this is not
the application.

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

**Since M9.25 this is no longer so.** The library, files, samples and results are
carried with pointer events by one gesture (`graph/carry.svelte.ts`, [carrying
things](ux/design-system.md#carrying-things)): the node is in the hand at once, at
the size it will have, held by its head, ports and connections that fit are
marked, Escape and leaving the window put it back. On a graph seen from far away
it says its name as the graph's nodes do. Measured in the recorded run of the
application (CI 49512665268, `27e978a`, 50 nodes): 9.7 / 12 / 40 ms, one late
frame. `e2e/interaction.mjs` now measures the same gesture on 1000 nodes and
while a workflow computes; those numbers are read from CI, not yet recorded here.
