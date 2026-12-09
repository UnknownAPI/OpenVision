# Handoff

The state of development for the next session. Update it at every push that
ends a session or an increment.

Last updated: 2026-12-09.

## Branches

| Branch | Content | State |
| --- | --- | --- |
| `claude/m4.1-quantities-geometry` | M4.1: quantities, units, invariants, planar geometry, desktop quantity editor | pushed; complete; not merged |
| `claude/m4-spatial-foundations` | based on the M4.1 branch: Git workflow in CLAUDE.md, specifications, this file, then M4.2 onwards | current work |

Nothing is merged into `main`; merging needs the user's approval.

## Where things stand

- Milestones 1–3 are done; Milestone 4 rows 1–28 are done (M4.1 quantities
  and geometry, M4.2 frames and transforms, M4.3 fixtures and image
  metadata, M4.4 regions of interest), rows 37–40 (M4.6 measurements,
  calibration, tolerances, the annulus extension proof) and rows 41–47
  (M4.7, the `examples/fixtured-inspection` demonstration; row 48 is
  partial until the desktop runs it on Windows). M4.V (rows 29–36, overlays and
  handles) is implemented and tested headless and with vitest; rows that
  need the running desktop are `partial` until checked on Windows
  ([roadmap](roadmap.md#milestone-4--spatial-vision-foundations)).
- The plan for the rest of M4 is
  [specifications/m4-spatial-vision-foundations.md](specifications/m4-spatial-vision-foundations.md).

## Next task

M4.8 — hardening and acceptance (rows 49–54): image ownership tests for
the new operations (masks, placed regions, crops sharing pixels), benchmark
figures for rasterization, localization and transforms in
`docs/benchmark-results.md`, all suites, documentation pass.

On Windows: build the desktop, run `pnpm e2e`, and try handle editing of a
rectangle, rotated rectangle and circle (constant and variable) in the
running app, and open `examples/fixtured-inspection` (rows 29–32, 34–36
and 48 are `partial` until then).

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` must be run on Windows. Rows verified only on Linux say so.

## Unresolved issues

- `--workspace` clippy/test and the desktop e2e suite have not been run for
  any M4.1+ change. `apps/desktop/src-tauri/src/lib.rs` was edited (image
  info clone, loading `ExampleSpatialExtension`) without compiling it.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
