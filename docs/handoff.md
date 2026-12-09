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

- Milestones 1–3 are done. Milestone 4 is implemented: rows 1–28 and
  37–47, 49–52 and 54 are done; rows 29–32, 34–36, 48 and 53 are `partial`
  because they need the built desktop, which only runs on Windows
  ([roadmap](roadmap.md#milestone-4--spatial-vision-foundations)).
- The plan for M4 was
  [specifications/m4-spatial-vision-foundations.md](specifications/m4-spatial-vision-foundations.md).

## Next task

Acceptance of M4 on Windows:

1. `pnpm build`, then `cargo clippy --workspace --all-targets -- -D
   warnings` and `cargo test --workspace` (the Tauri shell was edited
   without being compiled: `literal_overlays`/`move_handle` commands,
   `ExampleSpatialExtension`).
2. `pnpm tauri build --debug --no-bundle`, `cargo build -p ov-cli`,
   `pnpm e2e` (eight scenarios) and `pnpm e2e:spatial` (new, never run:
   fix its selectors if needed, then add it to `pnpm e2e`).
3. By hand: drag the handles of a rectangle, rotated rectangle and circle
   (constants in the inspector, a variable in the Variables panel), undo
   and redo; open `examples/fixtured-inspection`, show `block.placed` and
   `ring.placed` over the image.
4. Update rows 29–32, 34–36, 48 and 53 with what was seen.

Then the next milestone per the roadmap. Open performance issue: regions
are structured values, about 0.42 µs per vertex per operation
([benchmark-results.md](benchmark-results.md#milestone-4-spatial-operations)).

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` must be run on Windows. Rows verified only on Linux say so.

## Unresolved issues

- `--workspace` clippy/test and the desktop e2e suite have not been run for
  any M4.1+ change. `apps/desktop/src-tauri/src/lib.rs` was edited (image
  info clone, loading `ExampleSpatialExtension`, the `literal_overlays` and
  `move_handle` commands) without compiling it.
- `apps/desktop/e2e/spatial.mjs` has never run; its selectors were taken
  from the components and the other scenarios but not tried.
- Placing and converting regions costs about 0.42 µs per vertex (regions
  are structured values); most of the example's 0.45 ms run.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
