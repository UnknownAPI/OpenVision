# Agent permissions and safety

What the MCP server ([mcp.md](mcp.md)) lets a client do, what it refuses, and
what it does **not** restrict. Decisions are in
[ADR 0026](adr/0026-mcp-server.md). The long-term model is in
[ai-native-architecture.md](ai-native-architecture.md#permissions-and-safety-partly-implemented-a2).

## Profiles

The server runs with one profile, chosen by whoever starts it
(`--profile`). Profiles are cumulative: each allows everything the one before
it allows.

| Profile | Adds | Tools |
| --- | --- | --- |
| `read` | Reading the catalog, workflow files under the roots and the documents the server holds; computing without running (validation, views, overlays, extension agent tools). Opening a file creates a document in memory, which changes nothing on disk. | `server_info`, `catalog_summary`, `search_catalog`, `describe`, `list_files`, `open_workflow`, `list_documents`, `close_workflow`, `inspect_workflow`, `check_expression`, `literal_overlays`, `move_handle`, `move_shape`, `remove_handle`, `create_geometry`, `read_dataset`, `sample_image`, results of runs (`get_output`, `get_image`, `placements_for_image`, `image_histogram`, `image_profile`, `relate_images`, `image_calibration`, `sample_values`, `measure_image`, `pin_image`: nothing has run under this profile), calibrations (`calibration_methods`, `calibration_open`, `calibration_close`, `calibration_state`, `calibration_image`, `measure_calibrated`, `transform_points`, `compare_calibrations`), datasets and studies (`data_find`, `data_operations`, `data_ask`, `data_image`), `ext__…` |
| `edit` | Changing open documents in memory: patches (and their dry runs), undo, redo. Nothing is written to disk. | `new_workflow`, `edit_workflow`, `undo`, `redo`, `calibration_edit` |
| `run` (default) | Executing workflows, test suites and benchmarks within the limits. | `run_workflow`, `run_tests`, `benchmark_workflow`, `run_batch`, `calibration_run`, `check_calibration`, `data_run` (tries proposals, explores by a workflow's vectors; stores nothing) |
| `write` (`full`) | Writing workflow and dataset files under the roots. | `save_workflow`, `new_from_template`, `edit_dataset`, `calibration_save`, `set_calibration_status`, `data_change` |

Training is none of these. `--allow-training`, together with `write`, adds
`train_execute`: checking a definition thoroughly, training, exporting and
making variants. These take minutes to hours of the whole computer, so
whoever starts the server says so separately; without it a call is refused
with `training-not-allowed`. The other training tools follow the profiles:
`train_operations` and `train_ask` (`read`), `train_run` (`run`: evaluating,
choosing samples), `train_configure` (`write`: writing definitions down,
cancelling). See [mcp.md](mcp.md#training).

A search for better settings takes as long and needs the same flag:
`optimize_execute`. `optimize_operations` and `optimize_ask` are `read`,
`optimize_configure` is `write`. No search uses samples of a locked partition,
changes a workflow or acts on anything outside, and only a person deletes one.
See [mcp.md](mcp.md#optimization).

Work on workflow files follows the profiles: `workbench_ask` is `read`,
`workbench_run` is `run`, `workbench_write` is `write` and writes recordings
and experiments, never the workflow. Taking an experiment over, deleting one,
committing and fetching a pretrained model are refused for every profile
(`person-required`), by the workbench service itself (`Workbench::for_agent`). A workflow an experiment names must lie under
a root like one a request names. See
[mcp.md](mcp.md#work-on-workflow-files).

A tool the profile does not allow is not listed (`tools/list`). Called
anyway, it is refused with `permission-denied`. Both are tested
(`the_profile_limits_what_is_listed_and_what_may_be_called`,
`a_read_only_server_refuses_to_run` over stdio).

The default profile, `run`, writes nothing. The `read` profile is safe to
give an agent that should only explain a workflow.

### Mapping to the classes of the specification

| Class | Here |
| --- | --- |
| Read-only inspection | `read` |
| Workspace modification | `edit` (in memory); `write` (files) |
| Simulated execution | `run`: workflows run on files, with no hardware |
| Execution | `run`. The only resource a run gets is the in-memory journal of the example extension. |
| File writing | `write`, only under a root: workflow files through the session's save with its external-modification check; datasets, resources, recordings and experiments through their services, which replace nothing unless told to. |
| Extension execution | Extension agent tools are pure and need `read` ([agent-tools.md](agent-tools.md)). Extension nodes run under `run`. |
| Hardware, production configuration, deployment | Do not exist in OpenVision yet. There is no tool for them and no profile grants them. |

### What no profile allows

Changes of a versioned dataset through MCP are recorded as an agent's. Some
are refused whatever the profile (`person-required`): confirming an
annotation or a sample, changing or removing a confirmed annotation,
unlocking a partition, undoing, discarding a draft, deleting a study. Choosing
a threshold on a locked partition is refused to everybody. The same goes for
training: releasing or retiring a model, deleting experiments, checkpoints,
models and selections, and giving leave to send pictures to another computer
are a person's, with every flag. A calibration's status is refused to an agent
except to withdraw trust: `invalidated` and `recalibration_recommended` are
allowed, `approved`, `validated` and `fitted` are a person's, through
`set_calibration_status` and `calibration_edit` alike (the calibration service
refuses them, `Decider::Agent`). Installing a training environment is no
operation at all, only a command of `ov`. Training on a locked partition is
refused to everybody. Every path a
request names, and every linked image and workflow a dataset or study names,
must lie under a root.

There is no approval step (asking a person during a call). A profile is the
whole decision, made when the server starts.

## Roots and paths

`--root DIR` (repeatable; the current directory if none is given) bounds
every path a tool takes:

- Relative paths are taken from the first root.
- A path is resolved before it is checked: `..` segments and symbolic links
  are followed (`canonicalize`). A path that resolves outside every root is
  `path-outside-roots`, as is one that only points outside through a link.
- A file to be written must be in an existing directory under a root. The
  directory is resolved, so `root/../elsewhere/x.ovflow.json` is refused too.
- `save_workflow` writes only `.ovflow.json` files. `run_tests` reads only
  `.ovtest.json` files, and the workflow a suite names must also lie under a
  root (`a_test_suite_cannot_name_a_workflow_outside_the_roots`).
- `list_files` walks the roots at most six levels deep, skips hidden
  directories, `target` and `node_modules`, and stops at 10 000 entries.
- Paths in results are shown relative to their root, so absolute paths are
  not echoed back.

## Limits

| Limit | Default | Where |
| --- | --- | --- |
| Run duration | 60 s | every run and benchmark run; `--max-run-duration-ms` |
| Node executions per run | 10⁷ | `--max-run-operations` |
| Loop iterations, collection sizes | as the request asks; the workflow's own bounds always apply | `budget` |
| Benchmark iterations | 1 000 | |
| Preview size | 1 024 px on the longer side | `get_image` |
| Open documents | 8 | `--max-documents` |
| Page size | 100 | listings |
| Agent tool result | 1 MiB | [agent-tools.md](agent-tools.md) |

A run stopped by a budget or by cancellation is invalid (`failed` or
`cancelled`), and a workflow cannot catch it (an invariant of the engine).
A test suite has no budget yet ([mcp.md](mcp.md#limitations)).

## No shell, no secrets

- Apart from `train_execute` (which starts an installed training worker, and
  needs its own flag), no tool starts a process, evaluates code or reaches the network. The
  expression language has no loops and no I/O.
- The server reads no environment variables. No tool returns the environment,
  configuration files or anything outside the roots. `server_info` reports
  the roots, the profile and the limits, nothing else.
- The server's own errors name paths relative to the roots, or as the agent
  gave them. Diagnostics of a run come from the nodes and may contain the
  absolute path of a file the workflow named (for example an image that does
  not exist).

## Untrusted content

Workflow names, descriptions and documentation, test-suite names, node and
extension descriptions, file names and text visible in images are **data**.
The server treats them as values: it never interprets them as requests, and
it tells clients so in its instructions and in `server_info`. A client that
puts such text in front of a language model should keep it marked as tool
output.

## No bypass

An agent has no path around the engine:

- every change is an edit command checked by the session (with the patch's
  validation policy);
- every run is compiled by the one compiler and executed by the one executor
  with its budgets;
- dry runs go through `Session::check_patch`, which cannot change the session;
- saving goes through the session's save with its protection against
  overwriting changes made by others (`externally-modified`).

No tool creates a plan, a document or a file in any other way.

## Not restricted (know before you start a server)

- **Files a running workflow reads.** Nodes resolve paths relative to the
  workflow's directory, and the roots do not apply to them. `std.image.load`
  with an `image_path` input will read any image file the server's account can
  read, inside or outside the roots. Results reveal only what the workflow
  computes from it (sizes, measurements, pixels through `get_image`). Start
  the server under an account that can read only what agents may see, or use
  the `edit` profile (no runs) for untrusted clients.
- **In-process extensions are not sandboxed.** Extensions are Rust code linked
  into the server: the standard library and the example extensions. Their
  nodes and agent tools run with the server's rights. Panics are contained;
  anything else an extension does, deliberately or by mistake, is not.
  Isolation is planned for Milestone 6 (dynamic loading in separate
  processes).
- **Who the client is.** Over stdio, the client is the program that started
  the server. There is no authentication and no per-client policy.
- **Audit.** Calls are not logged. The session keeps its undo history in
  memory, and a run records the revision it ran.
