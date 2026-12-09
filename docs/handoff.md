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

- Milestones 1–3 are done; Milestone 4 rows 1–10 are done
  ([roadmap](roadmap.md#milestone-4--spatial-vision-foundations)).
- The plan for the rest of M4 is
  [specifications/m4-spatial-vision-foundations.md](specifications/m4-spatial-vision-foundations.md).

## Next task

M4.2 — coordinate frames and transformations (rows 11–17): `frame` fields on
points and vectors, `std.transform2d`, compose / invert / apply,
`std.frame_tree` and `std.frames.resolve`, `NodeError.code`.

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the four example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` must be run on Windows. Rows verified only on Linux say so.

## Unresolved issues

- `--workspace` clippy/test and the desktop e2e suite have not been run for
  any M4.1+ change.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
