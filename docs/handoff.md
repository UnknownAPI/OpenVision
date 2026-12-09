# Handoff

The state of development for the next session. Update it at every push that
ends a session or an increment.

Last updated: 2026-12-09.

## Branches

| Branch | Content | State |
| --- | --- | --- |
| `main` | Milestones 1–4 | PR #2 (M4) merged at `4bdf5d3` on 2026-12-09; PR #1 (M4.1 alone) closed, GitHub records it as merged because its commits were already in `main` |
| `claude/m4-spatial-foundations`, `claude/m4.1-quantities-geometry` | merged work | still on the remote; deleting them needs the owner's approval |
| `claude/m4.5-agent-access` | M4 closure and Milestone 4.5 (agent access, MCP) | complete, draft PR #3, from `main` at `4bdf5d3` |

## Where things stand

- Milestones 1–4 are merged. The M4 closure and Milestone 4.5 are on
  `claude/m4.5-agent-access`, draft PR #3 against `main`; merging needs the
  owner's approval.
- M4.5 (agent access): `crates/ov-mcp`, an MCP server over stdio (rmcp),
  with discovery, inspection, editing through patches, runs, tests and
  benchmarks under budgets and cancellation, images with a
  preview-to-source mapping, spatial values and overlays, extension agent
  tools, permission profiles with path roots, a scripted demonstration over
  real MCP (`examples/agent_demo`) and an evaluation harness
  (`examples/agent_eval`, tasks in `evaluation/tasks/`). Docs: `mcp.md`,
  `agent-tools.md`, `agent-permissions.md`, `agent-evaluation.md`,
  ADR 0026. Roadmap M4.5 rows: all filled; see there for what is partial.
- CI (GitHub Actions, PRs and `main`): on `02d7141` (run 48289316765)
  all five jobs are green, and all nine desktop end-to-end scenarios pass
  in the built application on `windows-latest`, each failing the build.
  They first ran there in this increment: a debug build now opens the
  WebView2 debugging port from `OV_E2E_DEVTOOLS_PORT` (wry overrode the
  environment variable), and the scenarios emulate a 1440×900 viewport.
- Specification of the current work:
  [specifications/m4.5-agent-access.md](specifications/m4.5-agent-access.md);
  later milestones: [later-milestones.md](specifications/later-milestones.md).

## Next task

Review and merge of PR #3 (owner's approval). After that, from the roadmap:
the open parts of M4 rows 29–32, 34, 36 and 55 (dragging handles in the
built application, a visual check of overlays), then Milestone 5 as
specified in `later-milestones.md`.

## Verification environment

Linux cloud container: headless crates (`cargo fmt`, `cargo clippy
--all-targets`, `cargo test`, the five example suites) and `pnpm
check/test/build` run here. The Tauri shell does not build (GTK/WebKit
libraries missing, not installed by policy), so `--workspace` commands and
`pnpm e2e` must be run on Windows. Rows verified only on Linux say so.

## Unresolved issues

- No end-to-end scenario drags an overlay handle in the built application:
  handle editing (M4 rows 29–32) and dragging through a placement (row 55)
  are covered by session and component tests only. Handles are drawn on a
  canvas, so a scenario needs their screen positions.
- The overlay drawings have not been checked visually: the CI screenshots
  could not be downloaded from the cloud container (the artifact host is
  blocked by its network policy).
- Placing and converting regions costs 0.2–0.5 µs per vertex because
  regions are structured values; measured for 4 to 10 000 vertices in
  benchmark-results.md; compact storage deferred.
- macOS is untested; the Tauri shell does not build in the Linux container.
- The connection-drag step of e2e scenario 1 is intermittently slow (known,
  see CLAUDE.md).
