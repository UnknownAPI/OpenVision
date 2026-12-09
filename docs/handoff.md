# Handoff

The state of development for the next session. Update it at every push that
ends a session or an increment.

Last updated: 2026-12-09.

## Branches

| Branch | Content | State |
| --- | --- | --- |
| `main` | Milestones 1–4 | PR #2 (M4) merged at `4bdf5d3` on 2026-12-09; PR #1 (M4.1 alone) closed, GitHub records it as merged because its commits were already in `main` |
| `claude/m4-spatial-foundations`, `claude/m4.1-quantities-geometry` | merged work | still on the remote; deleting them needs the owner's approval |
| `claude/m4.5-agent-access` | M4 closure and Milestone 4.5 (agent access, MCP) | current work, from `main` at `4bdf5d3` |

## Where things stand

- Milestones 1–4 are merged. In M4, rows 29–32, 34–36, 48 and 53 are
  `partial`: they need the running desktop.
- CI (GitHub Actions) runs on pull requests and on `main` only. On
  `4bdf5d3` all five jobs were green, but the Windows end-to-end step never
  reached its first check: the built application started without a WebView2
  debugging endpoint (`no web view on port 9347 after 20000 ms`), and the
  step is `continue-on-error`. What CI does verify on Windows and Linux:
  the Tauri shell compiles, passes clippy and its adapter tests, and
  `pnpm tauri build --debug --no-bundle` succeeds.
- Specification of the current work:
  [specifications/m4.5-agent-access.md](specifications/m4.5-agent-access.md);
  the product vision and later milestones were revised on 2026-12-09
  ([later-milestones.md](specifications/later-milestones.md)).

## Next task

Fixture-relative ROI editing is implemented (roadmap M4 row 55, partial
until the built app runs it). Next, in the order of the specification:
desktop end-to-end scenarios running on a hosted Windows runner (all of them,
including `e2e/spatial.mjs`);
then M4.5.1 onwards (MCP server `ov-mcp`).

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` must be run on Windows. Rows verified only on Linux say so.

## Unresolved issues

- The desktop end-to-end scenarios do not start on the hosted Windows
  runner (see above); none has run for an M4 change.
- `apps/desktop/e2e/spatial.mjs` has never run.
- Placing and converting regions costs 0.2–0.5 µs per vertex because
  regions are structured values; most of the fixtured example's 0.45 ms
  run. Measured for 4 to 10 000 vertices in benchmark-results.md; compact
  storage deferred.
- Fixture-relative editing (placements) has headless and component tests
  only; neither `e2e/spatial.mjs` nor a manual check covers it yet. Only
  the edited constant is drawn through the placement, not run values of
  another frame.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
