# Detached views and several monitors

State of 2026-12-15. Criterion 40 of the
[specification](../specifications/m9.25-ui-ux-product-experience.md) asks that detached views
and work over several monitors are verified, or their exact limitations written down. They
are **not** verified; this page says what there is, what the platform allows and what was not
tried.

## What the application does today

- **One window.** `src-tauri/tauri.conf.json` declares one window, `main` (1440 × 900,
  at least 960 × 600). Nothing in the code creates another (`WebviewWindow`, a second
  label) or reads the monitors (`availableMonitors`, `currentMonitor`).
- **Views lie beside each other inside it**: two workflows side by side (`view.split`,
  Ctrl \\), the picture beside the graph, the panel below, named arrangements of the window
  ([design-system.md](design-system.md#wires-and-finding-ones-way)). That is how an engineer
  puts the picture and the graph in sight at once today, on one monitor.
- **The window itself goes to any monitor** as every window of the system does: moved,
  maximised, or across two monitors. Its scale follows the monitor it is on
  (`devicePixelRatio`); `e2e/hidpi.mjs` checks ratios 1, 2 and the system's own, on one
  monitor.
- **Carrying stops at the window**: a node, a file, a sample or a result cannot be dropped
  into another window of the system ([design-system.md](design-system.md#carrying-things)).
- **Everything a window keeps** (documents, selection, results) lives in one web view and in
  one `AppState` of the Rust side. The capability `capabilities/default.json` is granted to
  the window `main` only.

## What Tauri 2 would allow

- More windows: `WebviewWindowBuilder` in Rust or `new WebviewWindow(label, …)` in the web
  view, each with its own web view; positions and sizes per monitor through
  `available_monitors` / `currentMonitor`; events between windows (`emit_to`, `listen`).
- What a detached view would need here, and what is not built: a capability for the new
  label (none is granted today); one source of truth shared by both web views (the
  frontend keeps its state per web view, so selection and the identity of a resource would
  have to be kept in the Rust side and sent to both); the image protocol (`ovimage:`) and the
  run results addressed per window; closing and the question about unsaved work
  (`Leaving`) per window; a place to remember on which monitor a view was.
- The specification forbids unreliable custom window behaviour for effect; none is planned
  until the above has an owner.

## What was not verified, and why

- **Two monitors**: the graphical CI runs on a Windows machine with one virtual monitor;
  nothing was tried with two. A move of the window between monitors of different scales,
  and a window across two of them, were not seen.
- **Several windows** do not exist, so placing the picture on one monitor and the graph on
  another cannot be done except by stretching the one window over both.
- macOS and Linux: the window was not looked at on them (the Linux container cannot build
  the shell).

## Status

Criterion 40: the limitations are written here; detached views are not implemented and
multi-monitor work is not verified.
