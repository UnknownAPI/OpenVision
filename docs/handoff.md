# Handoff

The state of development for the next session. Update it at every push that
ends a session or an increment.

Last updated: 2026-12-09.

## Branches

| Branch | Content | State |
| --- | --- | --- |
| `main` | Milestones 1–4 and 4.5 | PR #3 merged at `1638969` on 2026-12-09 (owner's authorisation in the M5 brief) |
| `claude/m5-vision-studio` | Milestone 5 (professional vision studio) | in progress, draft PR #4 against `main`; merging needs the owner's approval |
| `claude/m4-spatial-foundations`, `claude/m4.1-quantities-geometry`, `claude/m4.5-agent-access` | merged work | still on the remote; deleting them needs the owner's approval |

## Where things stand

- Specification: [specifications/m5-vision-studio.md](specifications/m5-vision-studio.md);
  status per criterion in the roadmap's Milestone 5 table.
- **M5.0 (closing M4).** A read-only test interface
  (`window.__openvisionTest`, `viewer/probe.ts`; debug builds started with
  `OV_E2E_DEVTOOLS_PORT` only) reports each viewer's transform, handles,
  mode and readiness. `roi-editing.mjs` and `spatial.mjs` drag handles with
  real mouse input in the built application on windows-latest; M4 rows
  29–32 and 55 are done with that evidence (CI run 48298545560 on
  `e4e1a5b`).
- **M5.1 (viewer).** ADR 0027: Canvas 2D over a tiled raster: an overview
  of ≤1024 pixels, then 512-pixel tiles (`ovimage://…?x=&y=&w=&h=&level=`,
  `encode_region`, OVRG) of the visible area, LRU cache 256 MiB; exact
  readout from level-0 tiles; keyboard navigation; device-pixel-ratio
  handling. `large-image.mjs` (6000×4000) verifies it in the built app.
  `viewer_bench` figures in benchmark-results.md. Doc: image-viewer.md.
- **Inspection.** Histograms and intensity profiles from source pixels
  (`ov_session::analysis`, session, desktop commands, viewer *Histogram* and
  *Profile tool*, MCP `image_histogram`/`image_profile`), verified against a
  generated image's formula in the built app.
- **Pins and comparison.** `Session::pin_image` (bounded, new handles,
  survives runs), MCP `pin_image`, viewer *Pin*/*Unpin*, a *Compare* pane
  with *Link views* for images of the same geometry. Component tests only.
- **Graph productivity.** Copy/paste (`Session::copy_nodes`,
  `paste_commands`: ordinary edit commands with fresh ids, applied as one
  batch; Ctrl+C/Ctrl+V on the canvas) and visual node groups (layout
  sidecar `groups`, `set_group`; version 3 only when a group exists; frames
  on the canvas). Headless tests for both; desktop by component tests only.
- **Overlay layers.** Layer list in the viewer (visibility, order, colour,
  width, opacity, hide all, global opacity) and click-to-pick
  (`viewer/layers.ts`, `OverlayLayers.svelte`). Presentation state only.
  Component tests only.
- **Placed overlays and drawings.** Run overlays of another frame are drawn
  through the run's one placement (`place_overlays`); `std.draw`,
  `std.draw.merge` and composite overlays (ADR 0028) colour and label
  shapes from expressions; `example.ring_check` uses them.
- **Datasets and batches.** `ov_session::{Dataset, OpenDataset, DatasetEdit}`
  (`*.ovdata.json`) and `Session::begin_batch` → `BatchJob::execute`
  (accepted/rejected/invalid/cancelled, agreement with expected);
  `ov dataset`, `ov batch --json`; `examples/fixtured-inspection/parts.ovdata.json`.
  Desktop: the Dataset tab (browse, step with arrows, classify, tag, run
  a batch, cancel) — component tests only; the new Tauri commands are
  compiled by Windows CI only. See docs/datasets.md.
- **Recomputation.** `DocumentState::recompute` (policy from declared
  capabilities, blockers with codes), `inputs_revision` on documents and
  runs (out-of-date results), obsolete runs refused with `superseded`;
  desktop toolbar switch *on change* (debounced). Component tests only in
  the desktop.
- **Debugger.** `ov_engine::DebugControl` in `RunOptions::debug` pauses
  the one real run before/after any node at any depth: breakpoints, pause,
  continue, step over/into/out; cancellation ends a pause; paused time is
  excluded from the budget and durations (ADR 0029, docs/debugging.md,
  `crates/ov-engine/tests/debugging.rs`). Session `RunRequest::debug`,
  `Session::pause_view`; Tauri `debug_workflow`, `debug_state`,
  `debug_command`, `set_breakpoints`; desktop inspector breakpoints,
  toolbar controls (Ctrl+F5, F8, F10, F11, Shift+F11), Debug tab. Component
  tests on Linux; `e2e/debugging.mjs` (twelfth scenario) passed with 9
  checks in CI run 48312297247 on `3232bc0`.
- **Drawing geometry.** `OverlayDefinition::with_creation(Gesture, …)`,
  `Registry::create_value`, `TypeDefinition::creation`,
  `Session::create_geometry` (through a placement too), Tauri
  `create_geometry`; viewer draw tool (click, drag, clicks) with backend
  previews, one edit per drawing; std geometry and the example annulus
  (ADR 0030). Component tests on Linux; `roi-editing.mjs` draws, undoes
  and redoes a circle with real mouse input (CI run 48313891776 on
  `a3b2722`, 33 checks). MCP `create_geometry` and the gesture in
  `search_catalog`.
- **Functions.** `DocumentState::functions` (`ov_session::function_index`):
  where each subgraph is used at any depth, what it runs, recursion, node
  types; `duplicate_subgraph`; MCP view `functions`; the node library
  shows uses (opening one goes to its graph and selects the node),
  dependencies and a duplicate button. Headless and component tests only.
- CI run 48313891776 on `a3b2722` (drawing): green, all twelve scenarios.
  CI run 48312297247 on `3232bc0` (debugger): green, all twelve scenarios.
  CI run 48309559437 on `00bd64d` (recomputation): green. CI run
  48308538123 on `3ecbe97`: all eleven scenarios passed, `roi-editing.mjs`
  with 29 checks; every scenario gates the build.

- **Demonstration.** `examples/vision-studio` (workflow, dataset with good,
  defective and four invalid samples, test suite) with headless, MCP and
  built-app scenarios (`e2e/vision-studio.mjs`, thirteenth). The application
  opens a dataset given as second argument. `std.image.load` has error codes;
  `dataset_folder` is absolute. Shared-service table in mcp.md; compatibility
  test over every example; MCP `functions` view.

## Next task

1. Read the CI result of the latest push: the first run of
   `e2e/vision-studio.mjs`, written without running it (no Windows here).
   Fix what fails, then record row 48's evidence.
2. Continue M5: drawing with modifiers and numeric entry, the rest of the
   debugger (run to node, paused images in the viewer without pinning),
   function categories and templates, shared services and restrictions (45, 47),
   the end-to-end demonstration (48), compatibility and test rows (49, 51).
   A built-app scenario for the Dataset tab would need a way to open a
   dataset without the native dialog. Rows still `open` in the roadmap are
   not started.

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` run on Windows CI only. Rows verified only on Linux say so.

## Unresolved issues

- No person has reviewed the screenshots of the e2e scenarios (CI artifact
  `e2e-screenshots`): artifact downloads are blocked by the container's
  network policy. image-viewer.md describes how to review the viewer by eye.
  Rendering checks so far are automatic (canvas pixels).
- HiDPI is verified by component tests and an emulated ratio only; no real
  HiDPI screen.
- macOS is untested; the Tauri shell does not build in the Linux container.
- Placing and converting regions costs 0.2–0.5 µs per vertex (structured
  values); compact storage deferred (benchmark-results.md).
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
