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
| `#/motion` | Motions next to what was held against them |

`?theme=light` and `?still` after the page choose the theme and reduced motion.

**Real:** the workflow, its 35 nodes and their definitions, the eleven pictures,
and what OpenVision computed for each (`record.mjs`, with `ov run`). **Played:**
editing and undoing happen in the page (the application sends a command to the
session), *Run* shows the recorded results, the study that can be started is a
clock, and what cannot be opened says so. The times of nodes were recorded
while the computer had other work.

`film.mjs` drives the pages with a real pointer in a browser without a window
and checks what the gestures did: how many commands, what an undo takes back,
that Escape changes nothing.
