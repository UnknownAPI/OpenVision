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
  on the canvas). Notes on the canvas (`CanvasComment`, `set_comment`),
  group colours, align/distribute, fit selection, find node, and one undo
  history for edits and layout steps (ADR 0031; layout version 4 only with
  a note or a coloured group). `e2e/graph-editing.mjs` (sixteenth scenario,
  16 checks, local Windows 11) drives moves with undo/redo, multi-select,
  align, a coloured group, a note, find, copy/paste and the saved layout.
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
  continue, step over/into/out, run to a node (`run_to`, inspector
  *Run to here*); a pause carries the values of every graph around it
  (`around`); paused images show in the viewer without pinning;
  cancellation ends a pause; paused time is
  excluded from the budget and durations (ADR 0029, docs/debugging.md,
  `crates/ov-engine/tests/debugging.rs`). Session `RunRequest::debug`,
  `Session::pause_view`; Tauri `debug_workflow`, `debug_state`,
  `debug_command`, `set_breakpoints`, `debug_run_to`; desktop inspector breakpoints,
  toolbar controls (Ctrl+F5, F8, F10, F11, Shift+F11), Debug tab. Component
  tests on Linux; `e2e/debugging.mjs` (twelfth scenario) passed with 9
  checks in CI run 48312297247 on `3232bc0`, and with 14 (run to node,
  paused images) locally on Windows 11 after the run-to change.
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
  test over every example; MCP `functions` view. `vision-studio.mjs`
  passed with 27 checks in the Desktop (windows-latest) job of CI run
  48321168194 on `692cb1c` and locally on Windows 11; rows 8, 34, 37, 38,
  39 and 48 are done with that evidence.
- **Fixes from the first local Windows session (2026-12-09).** A race in
  the engine test `stepping_over_into_and_out_of_a_subgraph…` (a second
  step could arrive after the run had paused again) failed CI run
  48321168194; the "not paused" checks now run after the run ended. The
  scenario saved before an undo had reached the document; `saved()` waits
  for "Modified" first. The viewer centred at 100 % half a device pixel off
  in a panel of odd size (`centered` snaps when given the ratio), and kept
  a stale readout when the view changed by key or button under a still
  pointer (it now re-reads the pixel under the pointer).
- **Viewer accuracy, HiDPI and layout (increment after b743945).** The
  canvas is sized from the observed device-pixel box (a fractional panel no
  longer gets a rescaled canvas). `OV_E2E_SCALE` (`1` default, `2`,
  `native`) and `page.emulate` in `e2e/cdp.mjs`; a closed DevTools
  connection now fails the scenario instead of hanging it. New scenario
  `e2e/hidpi.mjs` (fourteenth, 106 checks): ratios 1, 2 and native at
  odd and even sizes. Native ratio 2 verified on the 200 % Windows machine.
  Layout: structured fields stack their label (no sideways scroll in the
  Workflow panel), the type picker is capped at the panel width, the
  viewer's status line wraps between items. `layoutProblems` in
  `e2e/viewer.mjs` checks this in `hidpi.mjs` and `vision-studio.mjs`;
  the latter now asserts each shown sample's run input.
- **Geometry editing tools.** `HandleRole` in the SDK (`Overlay::with_role`;
  std geometry and the example annulus); Shift constrains drags by role and
  drawing drags to 45° steps (`viewer/constrain.ts`); a selected handle is
  moved by typed x/y or arrow keys through `move_handle`, one undo step
  each; polygon edge handles insert vertices. `roi-editing.mjs` (44 checks)
  drives it in the built app. ADR 0025 amended.

## Next task

Completion checklist (from the roadmap's M5 table, against the
specification; partial rows and what each still lacks):

- [~] 9 linked views: built-app scenario `compare.mjs` done; frames of
      different geometry still open.
- [x] 10 pins: `compare.mjs`.
- [x] 12, 13, 14, 16 layers: groups, lock, filter, line style, fill,
      multi-pick (built app). Purposes and presets: not done (free groups).
- [~] 17 overlay nodes: text and dimension done; mask, heatmap,
      transform/filter and rendering into an image not done.
- Auto-layout now sizes nodes by every port of their definition (also
      structured operations), so defaulted inputs no longer overlap.
- [~] 24 exploratory measurements: distance and angle through the profile
      tool (backend `Profile::angle`, uncalibrated); calibrated units need a
      generic calibration contract; circle/rectangle/area tools not built.
- [x] 25/26 debugger: values of the graphs around a paused subgraph,
      run to node, paused images in the viewer without pinning.
- [x] 19 (done, gaps): modifiers, numeric entry, vertex insertion done;
      still open: removing a vertex in the image.
- [x] 32, 34, 35, 36, 40 datasets: `datasets.mjs` (fifteenth scenario, 23
      checks, local Windows): create, import folder and files, thumbnails,
      classify, tag, filter, run a sample, batch, batch cancel, reopen.
      File dialogs answered through `OV_E2E_DIALOG_ANSWERS` (debug only).
- [x] 44 (done, gaps): function categories (workflow format 4: a
      subgraph's `category`, migrated from 3 by restamping; examples
      stamped 4), a workflow from a template (session, Tauri, MCP
      `new_from_template`, toolbar). Still open: importing a function from
      another workflow; cross-project libraries.
- [x] 42, 43 graph productivity: notes, colours, arrange, find, layout
      undo; built-app scenario `graph-editing.mjs`.
- [x] 46 MCP: audit (docs corrected to the code's permissions), `sample_image`,
      stdio protocol test of every M5 tool. Batch cancel is wired through the
      request token (tested over stdio for `run_workflow` only).
- [x] 53 performance and memory: `m5_bench` on Windows 11 (benchmark-results.md);
      web-view frame rates, hit testing and app memory not measured.
- [~] 54 macOS: `macos-latest` added to the headless and desktop CI jobs;
      platforms.md (no interaction harness for WKWebView, manual procedure).
      Check the first CI run with macOS.
- [ ] 55, 56: documentation and final acceptance review.

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` run on Windows CI only. Rows verified only on Linux say so.

Windows 11 development machine (2026-12-09): everything, including
`--workspace`, the six example suites and all e2e scenarios (14 since `hidpi.mjs`), passed
locally at each pushed commit of 2026-12-09.

## Unresolved issues

- No person has reviewed the screenshots of the e2e scenarios (CI artifact
  `e2e-screenshots`): artifact downloads are blocked by the container's
  network policy. image-viewer.md describes how to review the viewer by eye.
  Rendering checks so far are automatic (canvas pixels).
- E2E practice (user's request, 2026-12-09): run only the scenarios a change
  touches; the full `pnpm e2e` once before the final milestone review.
- `hidpi.mjs` readout steps were flaky (a pointer move to the position the
  pointer already had fires no event); fixed by arriving from nearby, 3/3
  since. `vision-studio.mjs` now waits for each layer toggle to apply.
- Native HiDPI is verified on one Windows machine (ratio 2); CI runners
  report their own ratio (likely 1).
- Twice in about eight local runs the DevTools connection closed in the
  middle of a scenario (code 1006): once in `hidpi.mjs` (then a hang, now
  an error), once in `roi-editing.mjs` during a full `pnpm e2e`; both passed
  on rerun (roi-editing five times alone). Cause unknown; `roi-editing.mjs`
  now reports whether the application was still running.
- Screenshots 70–76 and 80–81 were looked at by Claude on the Windows
  machine (not by a person). The two layout faults seen in 70–76 are fixed.
- macOS is untested; the Tauri shell does not build in the Linux container.
- Placing and converting regions costs 0.2–0.5 µs per vertex (structured
  values); compact storage deferred (benchmark-results.md).
- Found by the new scenarios and fixed (2026-12-09): automatic
  recomputation never turned on in the desktop (`host-resources` blocked
  every workflow; removed, see editing-session.md); `foreground-ratio.mjs`
  expected format version 3 after the bump to 4 (CI runs 48380869305 and
  48383934476 failed there; it now reads the version from the example).
- CI run 48370443775 on `8cbc780`: `roi-editing.mjs` timed out waiting for
  the five nodes (0 checks) — a start-up flake; the next run passed.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
