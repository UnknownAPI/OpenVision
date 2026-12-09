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
- CI on `f693af2` (run 48299699461): all five jobs green; the nine M1–M4
  scenarios and `large-image.mjs` (23 checks) pass and gate the build.
  `roi-editing.mjs` is still `continue-on-error`. Its runs so far: 26
  checks then a ratio-2 timeout (48298545560, 48300598918: the page's
  devicePixelRatio stayed 1 after `Emulation.setDeviceMetricsOverride`),
  and 21 checks then wheel events lost (48301709882). Since then the
  viewer also reads the ratio from a device-pixel-box ResizeObserver, a
  timeout prints the page's own `devicePixelRatio`, and a wheel event that
  changed nothing is resent (logged). Results pending.

## Next task

1. Read the CI result of the latest push for `roi-editing.mjs`. If the
   page's own `devicePixelRatio` stays 1 under the emulation, WebView2 does
   not apply `deviceScaleFactor` through CDP: then test ratio 2 another way
   (e.g. `Emulation.setPageScaleFactor` is not the same thing; consider
   documenting ratio 2 as component-tested only) and do not claim it. When
   the scenario passes in full, remove its `continue-on-error` and update
   M5 rows 5 and 52.
2. Continue M5: overlays of other frames through placements (row 15),
   styles carried by values and overlay construction nodes (rows 17–18),
   interactive geometry creation (19–20), debugger (25–29), recomputation
   policies (30–31), datasets and batch execution (32–41), functions and
   templates (44), MCP for the new capabilities (46), the end-to-end
   demonstration (48). Rows still `open` in the roadmap are not started.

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
