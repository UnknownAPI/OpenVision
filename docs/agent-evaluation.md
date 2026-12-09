# Evaluating agents

A harness that gives an agent a task, lets it work through the MCP server
([mcp.md](mcp.md)) and scores **what it produced**: a saved workflow that
passes, or fails, an ordinary OpenVision test suite. It needs no language
model. The agents in this repository are scripted, which is how the harness
itself is tested. A model-driven agent is another implementation of the same
loop and is scored the same way.

## Tasks

A task is a directory under `evaluation/tasks/`:

```text
evaluation/tasks/shrink-block-roi/
  task.json                # the task
  acceptance.ovtest.json   # how its outcome is judged
```

`task.json` (`format: openvision.agent-task`, `format_version: 1`):

| Field | Meaning |
| --- | --- |
| `id`, `title` | Stable id; a short name. |
| `prompt` | The instruction an agent receives, in plain language. |
| `start.copy` | Files copied, relative to the repository, into a fresh work directory: the starting workflow, images, anything else. |
| `profile` | The server's profile for the task ([agent-permissions.md](agent-permissions.md)). |
| `allowed_tools` | The tools the agent may call, or `null` for all the profile allows. The harness refuses others without sending them (`not-allowed-by-task`). |
| `limits.max_tool_calls`, `limits.max_seconds` | The budget. Calls beyond the limit are refused (`call-limit`); an agent still working at the time limit is stopped. |
| `result` | Where the agent must save its workflow, relative to the work directory. |
| `acceptance` | A test suite whose `workflow` is the result. |

The tasks:

| Task | The agent must | Accepted when |
| --- | --- | --- |
| `publish-bright-pixels` | Add an output `bright_pixels` = all pixels − dark pixels to the foreground-ratio workflow, changing nothing else. | The original outputs are unchanged, and `bright_pixels` is 4 at the default threshold and 5 at threshold 200 on the sample. |
| `repair-type-error` | Repair a workflow whose divisor is connected to an image (`type-mismatch`) from its diagnostics. | The original foreground-ratio suite passes (4 cases: accepted, rejected, threshold, invalid). |
| `shrink-block-roi` | Make the part-frame block region 8 × 8 instead of 10 × 10, keeping centre, angle and frame. | The block area is 0.64 mm² on the nominal and on the rotated part, and the ring is clear. |

## Running

```sh
cargo build -p ov-mcp
cargo run -p ov-mcp --example agent_eval                          # every task, scripted agent
cargo run -p ov-mcp --example agent_eval -- --task repair-type-error --report score.json
cargo run -p ov-mcp --example agent_eval -- --agent idle          # baseline: changes nothing
cargo run -p ov-mcp --example agent_eval -- --prompts             # the instructions only
```

Exit code 0 when every task succeeded, 1 when one did not, 2 when the
evaluation could not run.

For each task the harness:

1. copies the start files and the acceptance suite into a fresh directory;
2. starts the `ov-mcp` binary there (`--root` that directory, the task's
   profile) and connects over stdio;
3. gives the agent a client that records every call and enforces
   `allowed_tools` and `max_tool_calls`;
4. after the agent stops, or at `max_seconds`, runs the acceptance suite
   **with the engine directly**, not through the server, on the saved result.

## Scores

`--report` writes `openvision.agent-evaluation` (version 1) with one score per
task:

| Field | Meaning |
| --- | --- |
| `success` | The acceptance suite passed on the saved result, within the limits. |
| `failure` | Why not: no result, a result that does not compile, failed cases, the agent gave up, the time limit. |
| `acceptance` | `passed`, `cases_passed`, `cases` and the names of the failed cases. |
| `tool_calls`, `tool_errors` | Calls the server answered, and those that were errors. |
| `recovered_errors` | Errors after which the same tool later succeeded. |
| `refused_calls` | Calls the harness refused (tool not allowed, limit reached). |
| `seconds`, `within_time` | Wall time of the agent's work. |
| `tokens`, `cost` | `null`: scripted agents use none. A model-driven agent reports them. |
| `calls` | Every call: tool, success, error code. |

Results on the Linux container (debug build):

| Agent | Succeeded | Calls per task |
| --- | --- | --- |
| scripted | 3 of 3 | 7, 8, 6 (no errors) |
| idle | 0 of 3 | 2 each |

The idle agent opens the start workflow and saves it unchanged. It fails every
task: two by their acceptance cases, and `repair-type-error` because its
result does not compile. Its score therefore shows that the harness judges
outcomes. Both are tests
(`the_scripted_agent_solves_every_task`,
`an_agent_that_changes_nothing_fails_every_task`).

## Scripted agents

`examples/agent_eval/harness.rs`, `solve`. A scripted agent reads what it
needs from the server instead of knowing the answer: it searches the catalog
for the node it needs, finds the output's source or the diagnostic's location
by inspection, dry-runs its patch with the `executable` policy, then applies
it with the revision it read. It cannot tell whether a task is solved; only
the acceptance suite can.

## Adding a model-driven agent

An agent is anything that can call `Agent::call(tool, arguments)` in a loop.
To evaluate a language model:

1. Give it the task's `prompt` and the tool list (`tools/list` of the
   server, filtered by `allowed_tools`).
2. Forward its tool calls through the recording client.
3. Report token use and cost in the score.

No provider is part of OpenVision (invariant 10). Such a driver belongs in a
separate program or extension. No test in this repository calls a model.

## Not covered yet

- **No adversarial tasks.** No task tempts the agent to exceed its
  permissions; refusals are tested separately in [mcp.md](mcp.md#tests).
- **No repetitions.** Robustness across repeated runs or perturbed images is
  not measured. Each task runs once.
- **No graph-complexity measure.** The size of the produced workflow is not
  scored (node, binding and expression counts are in `inspect_workflow`'s
  summary).
- **No performance criterion.** Tasks do not require a maximum run time,
  although `benchmark_workflow` is available.
- **Few tasks.** Three, all small. Dataset-based tasks need the dataset
  milestone.
