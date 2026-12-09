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
- CI on `f693af2` (run 48299699461): all five jobs green; the nine M1–M4
  scenarios and `large-image.mjs` (23 checks) pass and gate the build.
  `roi-editing.mjs` is still `continue-on-error`: it passed 26 checks in
  run 48298545560 (then the ratio-2 step timed out); in run 48299699461
  the first wheel step did not reach the viewer. The latest push adds a
  pause between pointer move and wheel, and the viewer re-reads the ratio
  on resize; its result is pending.

## Next task

1. Read the CI result of the latest push. When `roi-editing.mjs` passes
   on the runner in full, remove its `continue-on-error` and update roadmap
   M5 rows 5 and 52. If the ratio-2 step still times out, the scenario now
   prints the viewer's snapshot: start from that.
2. Continue M5 in the order of the specification: graph productivity
   (groups that do not change semantics, copy/paste as an edit command with
   fresh ids), overlay layer manager and styling, interactive geometry
   creation, debugger, recomputation policies, datasets and batch
   execution, functions and templates, the end-to-end demonstration.
   Rows still `open` in the roadmap are not started.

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
