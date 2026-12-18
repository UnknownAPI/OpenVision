# The MCP server (`ov-mcp`)

`ov-mcp` gives AI agents and other programs the editing session, the engine and
the catalog of OpenVision as [Model Context Protocol](https://modelcontextprotocol.io)
tools. It is the same backend the desktop editor and the `ov` CLI use: the server
decides nothing about workflows itself. Validation, editing, execution and spatial
semantics belong to `ov-session` and `ov-engine` ([ADR 0026](adr/0026-mcp-server.md)).
The tools themselves live in `ov-agent`, which every agent adapter shares (this
server and, from M9.5, the desktop's assistant; [ADR 0087](adr/0087-one-tool-layer-for-every-agent.md));
`ov-mcp` only translates the protocol.

It needs no Tauri, GUI, language model, API key, cloud service or network
connection. It speaks MCP over **stdio** (protocol versions 2025-11-25 and
2026-07-28, through the official Rust SDK `rmcp` 3.12). Protocol messages go to
stdout and messages for people go to stderr.

Related documents:

- [agent-tools.md](agent-tools.md): tools that extensions contribute;
- [agent-permissions.md](agent-permissions.md): profiles, roots, what is not
  restricted;
- [agent-evaluation.md](agent-evaluation.md): the evaluation harness.

## Starting it

```sh
cargo build --release -p ov-mcp
target/release/ov-mcp --root path/to/project --profile run
```

| Option | Default | Meaning |
| --- | --- | --- |
| `--root DIR` (repeatable) | the current directory | Every path a tool names must lie inside a root. Relative paths are taken from the first root. |
| `--profile read\|edit\|run\|write` | `run` | What tools may do ([agent-permissions.md](agent-permissions.md)). `full` is an alias of `write`. |
| `--max-run-duration-ms N` | 60 000 | Upper bound on every run's duration. A request can ask for less, never more. |
| `--max-run-operations N` | 10 000 000 | Upper bound on node executions per run. |
| `--max-documents N` | 8 | Workflows held open at once. |

Exit codes: 0 when the client closes the connection, 2 when the server cannot
start (a bad option, a missing root, an extension that does not load).

### Connecting Claude Code

```sh
claude mcp add openvision -- /absolute/path/to/ov-mcp --root /absolute/path/to/project
```

Claude Code then lists the tools as `mcp__openvision__<tool>`. This command
follows Claude Code's documented `claude mcp add` syntax. **Using the server
from Claude Code has not been verified for this milestone.** Every verified
claim in this document comes from the rmcp client in the tests and the
demonstration.

### Other clients

Most MCP hosts take a JSON entry of this form:

```json
{
  "mcpServers": {
    "openvision": {
      "command": "/absolute/path/to/ov-mcp",
      "args": ["--root", "/absolute/path/to/project", "--profile", "run"]
    }
  }
}
```

The server reads no environment variables, so a host may start it with an
empty environment (the tests do).

## Tools

The server lists only the tools its profile allows. Every tool carries
`readOnlyHint`, `destructiveHint` (true for `save_workflow`,
`calibration_save` and `set_calibration_status`) and
`openWorldHint` false.

| Tool | Needs | What it does |
| --- | --- | --- |
| `server_info` | read | Versions, profile, roots, limits and supported file formats. Call it first. |
| `catalog_summary` | read | Counts of nodes, types, functions, operations, extensions and agent tools, plus node categories. |
| `search_catalog` | read | Lists one kind of entry, filtered by words, category or extension; paginated. |
| `describe` | read | The full definition of one node, type, function (all signatures), operation, extension, agent tool or the expression language. |
| `list_files` | read | Workflow (`.ovflow.json`) and test suite (`.ovtest.json`) files under the roots; paginated. |
| `open_workflow` | read | Opens a workflow file as a document (`d1`, `d2`, …). |
| `list_documents` | read | Open documents with revision, dirty flag, validity and last run status. |
| `close_workflow` | read | Closes a document; refuses with `unsaved-changes` unless `discard_changes`. |
| `inspect_workflow` | read | Views of a document; see below. |
| `check_expression` | read | Compiles an expression for a target without changing anything. |
| `literal_overlays` | read | How a value of a spatial type is drawn, optionally placed into another frame. |
| `move_handle` | read | The value after a handle is dragged to a point. Nothing changes; apply the result with `edit_workflow`. |
| `move_shape` | read | The value moved as a whole from one point to another, also a polygon, which has no handle for all of it. Nothing changes. |
| `remove_handle` | read | The value without a vertex. Nothing changes. |
| `create_geometry` | read | A value made from points the way a person draws it (the type's `creation` gesture in `search_catalog`), optionally through a placement. Nothing changes; apply the result with `edit_workflow`. |
| `read_dataset` | read | A dataset manifest's samples (ids, paths, tags, expected classification), filtered and paged, and missing or changed files ([datasets.md](datasets.md)). |
| `sample_image` | read | A PNG preview of one dataset sample's image file (under a root) without running anything. |
| `get_output` | read | The outputs of one node in the last run, nested ones as `call/0/node`. |
| `get_image` | read | A PNG preview of an image of the last run, with its mapping to the source. |
| `placements_for_image` | read | The poses of the last run that place a frame onto an image's frame. |
| `image_histogram` | read | Per-channel histograms (256 bins, min, max, mean, σ) of an image of the last run, whole or a pixel rectangle, from its source pixels. |
| `pin_image` | read | Keeps an image of the last run across later runs under a new handle, or with `unpin` releases it; returns the pinned images. |
| `image_profile` | read | The source values along a segment in pixel coordinates, one sample per pixel of length (at most 4096 samples), with the segment's length and angle (degrees, counter-clockwise from +x, y down) as an uncalibrated measurement. |
| `relate_images` | read | How two images relate in space (ADR 0032): `same_acquisition`, `shared_frame`, `placed` (through a pose of the last run, such as a pattern match: `via`) or `unrelated` with a coded problem (`ambiguous-placement` lists the `candidates`; pass one as `through`); the pixel map from one to the other and what linked views can show exactly. |
| `image_calibration` | read | Whether an image carries a valid calibration (identity, version, metres per frame unit), how its pixels map into its frame, which measurements can be physical, the length units. |
| `sample_values` | read | The exact values of one pixel of an image of the last run (one per channel, null for no value): a raster overlay's mask, class or field value at a point, read through the handle of its values without transferring the raster. |
| `measure_image` | read | Measures a segment, circle, rectangle or polygon given in pixel coordinates: pixel values always, physical values where the calibration and mapping make them exact, `limitation` otherwise. With `through` it measures on the calibrated plane a mapping of the last run leads to, perspective and distortion included. Exploratory: changes nothing. |
| `calibration_methods` | read | The nodes that describe a target, find it, compute a calibration and judge one, extensions' included; with `node` one of them with all its settings ([calibration.md](calibration.md)). |
| `calibration_open`, `calibration_close` | read | A calibration project (`c1`, …) from an observation file, or a new one. Every file it names must lie under a root. |
| `calibration_state` | read | Target, methods, views with status and errors, the last calibration with residuals, validation and warnings; one view in full; the plots. |
| `calibration_image` | read | A PNG preview of a view, undistorted or rectified if asked. |
| `measure_calibrated` | read | A measurement between image positions on a calibrated plane, with its uncertainty and, with limits, `pass`, `fail` or `indeterminate`. Exploratory. |
| `transform_points` | read | Positions through a calibration, each with its result or why it has none. |
| `compare_calibrations` | read | What differs between two calibrations, and by how much over the region both hold in. |
| `calibration_edit` | edit | Studio commands as one change or none, with `expected_revision`, `dry_run`, undo and redo. |
| `calibration_run` | run | Adds images and looks for the target, looks again, or estimates and validates; cancellable. |
| `check_calibration` | run | Whether a calibration may be used: status, an image that belongs to it or not, validation with the views of a project. |
| `calibration_save` | write | The project, its target or its calibration as files under a root. |
| `set_calibration_status` | write | Approves, invalidates or marks a calibration file, with a note. |
| `data_find` | read | The versioned datasets under a folder ([dataset-studio.md](dataset-studio.md)). |
| `data_operations` | read | Every operation on datasets, annotations and studies, with an example and the tool that carries it out. |
| `data_ask` | read | An operation that changes nothing: samples a query finds, one sample, checks, duplicates, leakage, quality, results of a study, comparisons, thresholds, measurement analyses, reports. Answers over 200 000 bytes are refused (`answer-too-large`). |
| `data_run` | run | An operation that runs a workflow and stores nothing: proposals without `apply`, assistance, exploration by a workflow's vectors. |
| `data_change` | write | An operation that writes: create, import, edit, split, freeze, proposals with `apply`, export, studies. Recorded as an agent's: it cannot confirm annotations, unlock a partition or delete a study (`person-required`). |
| `data_image` | read | A PNG preview of a sample, or of what a study showed the workflow. |
| `ext__…` | read | Tools contributed by extensions ([agent-tools.md](agent-tools.md)). |
| `new_workflow` | edit | Opens an empty document (to be edited; nothing is written). |
| `edit_workflow` | edit | Applies or dry-runs a patch: a list of edit commands, atomic. |
| `undo`, `redo` | edit | One step, guarded by the expected revision. |
| `run_workflow` | run | Runs a document with inputs, variables, a budget and cancellation. |
| `run_batch` | run | Runs a document once per dataset sample: accepted, rejected, invalid (with the failing node and code) and cancelled kept apart, and agreement with expected classifications. Every sample file must lie under a root. |
| `run_tests` | run | Runs a test suite file. |
| `benchmark_workflow` | run | Times repeated runs of a document. |
| `save_workflow` | write | Writes a document under a root. A missing folder of `path` is refused (`not-found`) unless `create_folders` is true: then it is created, only below an existing folder inside a root and only for plain names (showcase G12). |
| `plot_output` | read | A diagnostic plot of a node output of the last run (ADR 0043): axes, series, markers with their state, levels and where it lies in the image; `run_workflow` lists outputs with plots under `spatial.plots`. |
| `export_resource` | write | Saves a node output of the last run as resource files under a root (ADR 0042): refuses existing files unless `overwrite`, reads them back to verify. |
| `inspect_resource` | read | Reads and checks a resource file under a root: type, format, version, files, size, name, checksum. |
| `reference_resource` | edit | Checks a resource file and adds its loader node to a document as one change, guarded by the expected revision; inputs the format pins (a model's version and checksum) are set from the file. |
| `list_resource_formats` | read | The registered resource formats, with the source files a format can be created from and the JSON Schema of its options (ADR 0057). |
| `preview_resource` | read | What creating a resource of a format from a source file under a root with the given options would give: name, checksum, details and tables. Writes nothing. |
| `create_resource` | write | Creates a resource from a source file under a root (a model file becoming a model resource) and saves it under a root, verified by reading it back; existing files are refused unless `overwrite`. Same operation as `ov resource create` and the desktop's Resources panel. |
| `edit_dataset` | write | Creates a dataset manifest (never over a file) or applies dataset edits, saved once or not at all; imported images must lie under a root. |
| `new_from_template` | write | Writes a new workflow file `path` (under a root, not existing yet) with the content of the workflow file `template` and its layout, and opens it; the template is never written; an existing `path` is `file-exists`. |

`get_output`, `get_image`, `placements_for_image`, `image_histogram`,
`image_profile` and `pin_image` read the results of a run and change
nothing on disk, so they need only `read`; with the read profile nothing has
run, and they answer `no-run` or `stale-image`.

### Training

| Tool | Permission | |
| --- | --- | --- |
| `train_operations` | read | Every operation on training backends, experiments, models and the choice of samples, with an example and the tool that carries it out, or `person` where only a person can. |
| `train_ask` | read | An operation that changes nothing: backends, environment, architectures, what can be learned from a dataset, a definition to begin with, experiments with curves, comparisons, models with their evidence, review queues. |
| `train_run` | run | Evaluates a model with a study, proves it again, chooses samples worth a review, writes what a model says as proposals. |
| `train_configure` | write | Writes experiments down, copies, sweeps, cancels; skips or defers samples of a queue. |
| `train_execute` | `--profile write --allow-training` | Checks thoroughly, trains, exports, makes variants. `start` returns at once; `train_ask` with `experiment` says how far it is. |

Each takes the `dataset` and a `request` as `train_operations` shows
it. What agents cannot do whatever the flags:
[agent-permissions.md](agent-permissions.md). Tested over the protocol in
`crates/ov-mcp/tests/training.rs`, with the example backend and no language
model.

### Optimization

| Tool | Permission | |
| --- | --- | --- |
| `optimize_operations` | read | Every operation on optimizations ([optimization.md](optimization.md)), with an example and the tool that carries it out. |
| `optimize_ask` | read | Searches there are, settings of a workflow that could be varied, optimizations, trials with their reasons, the trade-off, two trials sample by sample. |
| `optimize_configure` | write | Writes a search down, gives it more budget, stops it, records a choice as an agent's (the answer is a patch that is not applied), evaluates a chosen trial on other samples. |
| `optimize_execute` | `--profile write --allow-training` | Searches. Waits until the budget is used; cancelled, it goes on with the next `run`. |

Tested over the protocol in `crates/ov-mcp/tests/optimize.rs`.

### Work on workflow files

| Tool | Permission | |
| --- | --- | --- |
| `workbench_operations` | read | Every operation of this service, with an example and the tool that carries it out, or `person`. |
| `workbench_ask` | read | Runs and changes nothing: the plan, dependencies of a node, recorded runs and their events in pages, comparisons, experiments and what could be taken over as a patch, files of a project and who uses them, tasks, what explains something, and what git knows of a folder with files compared by meaning. |
| `workbench_run` | run | Runs a workflow and writes nothing: profile, what is used again, previews, a recorded run again. |
| `workbench_write` | write | Writes files of its own: recordings, experiments and their runs, a preview as PNG, the files of an example; stages files and writes a decided conflict; stops a task. |

With `optimize_…` and `benchmark_workflow` these are what an agent needs to find
a bottleneck, try something in an experiment, and propose it with evidence.
Taking an experiment over into the workflow (`experiment_promote`) is a
person's: an agent gets the patch and proposes it. So is a commit (`git_commit`): an
agent stages and proposes the message ([version-control.md](version-control.md)). Every run has the limits of
the server. Tested over the protocol in `crates/ov-mcp/tests/workbench.rs`.

### Inspection views

`inspect_workflow` takes `view`. All views are derived from the document and
carry its `content_hash`. They are read-only, and none is accepted back as
input.

| View | Content |
| --- | --- |
| `summary` (default) | Name, validity, execution order, counts and sizes, interface, variable names, node ids and kinds, subgraph ids, diagnostics. |
| `full` | `ov inspect --json` of the document ([machine-interface.md](machine-interface.md#describing-a-workflow-ov-inspect)). |
| `compact` | The compact text projection; it names what it omits. |
| `diagnostics` | Validity and diagnostics only. |
| `interface` | Inputs, outputs and variables. |
| `functions` | Every subgraph as a reusable function: the nodes that run it, the subgraphs it runs, the node types it uses ([subgraphs.md](subgraphs.md#subgraphs-as-reusable-functions)). |
| `node` | One node (`node`, optionally `subgraph`). |
| `neighbourhood` | One node, its neighbours up to `depth` (default 1, at most 10), the connections between them and `nodes_omitted`. |
| `subgraph` | One subgraph's inspection. |
| `spatial` | Variables with their types and values, plus the overlays and placements of the last run. |

`max_nodes` limits the size of `full`, in the same way as `ov inspect --max-nodes`.

## Conventions

**Results.** A successful call returns `structuredContent` with `schema`
(`openvision.mcp.<tool>`, `openvision.mcp.agent_tool` for extension tools) and
`schema_version` (1). Image previews are additional `image` content blocks.

**Errors.** A tool that fails returns `isError: true` and a structured error,
never a protocol error:

```json
{"schema": "openvision.mcp.error", "schema_version": 1,
 "code": "stale-revision", "message": "…", "diagnostics": [ … ], "details": { … }}
```

`code` is stable. The server raises these codes itself:

| Code | Meaning |
| --- | --- |
| `invalid-arguments` | Arguments missing, of the wrong JSON type, or outside their range. |
| `unknown-tool` | No such tool. |
| `permission-denied` | The profile does not allow the tool. |
| `path-outside-roots` | A path leaves the roots (after resolving `..` and links). |
| `wrong-tool` | The operation, as asked, belongs to another of `data_ask`, `data_run` and `data_change`. |
| `answer-too-large` | The answer of a dataset operation is over the limit: ask for a page or a narrower query. |
| `path-reserved` | A path in a project's `.openvision`, which holds the person's conversations and settings: no tool writes there. |
| `release-limit` | An engineering task released its building reserve twice, or without progress since the last release. |
| `person-required` | Only a person does this: confirm annotations, unlock a partition, delete a study. |
| `path-not-allowed` | A dataset or study names a file outside the roots. |
| `not-found` | No such file, catalog entry, node, subgraph or output. |
| `invalid-cursor` | A cursor that was not returned by the server. |
| `unknown-document` | No open document of that id. |
| `too-many-documents` | The document limit is reached. |
| `unsaved-changes` | Closing a document that has changes. |
| `no-path` | Saving a new document without `path`. |
| `no-run` | Reading results before a run. |
| `run-failed` | A benchmark run did not complete, so nothing was measured. |
| `invalid-workflow` | A test suite or benchmark of a workflow with errors (with diagnostics). |
| `test-suite` | A test suite that cannot be read. |
| `already-exists` | `edit_dataset` with `create` where a file exists. |
| `unreadable-image` | `sample_image` could not decode the sample's file (the reader's message says why). |
| `agent-tool-failed` | An extension tool refused its arguments or failed (a panic included). |
| `internal` | The tool stopped unexpectedly. The document is unchanged. |

Codes from the backend pass through unchanged:

- session errors as their kind, with `-` for `_`: `stale-image`,
  `externally-modified`, `run-input`, `nothing-to-undo`, …;
- placement errors as their precise code: `frame-mismatch`, `stale-fixture`;
- dataset errors as their code: `dataset-io`, `dataset-format`,
  `unknown-sample`, `dataset-too-large`, `dataset-invalid`; a batch that
  cannot be carried out (no or several boolean outputs) is `batch`;
- patch errors as their patch code: `stale-revision`, `operation-rejected`,
  `not-executable`, … ([transactions.md](transactions.md)).

Diagnostics keep the codes listed in [execution-model.md](execution-model.md).

**Revisions.** Every change names the revision it was made against:
`edit_workflow` (unless `dry_run`), `undo` and `redo`. A mismatch is
`stale-revision`, with the current revision in `details`. Read the revision
with `list_documents` or from any document summary.

**Atomicity.** `edit_workflow` takes the operations of a patch
([transactions.md](transactions.md)): edit commands with transaction-local
`ref`s. Either all of them apply as one revision and one undo step, or none
does. `policy` (`structural` by default, or `valid` or `executable`) decides
whether a result with errors is accepted. With `dry_run: true` the patch is
evaluated on a copy through `Session::check_patch`, which cannot change the
session; no revision is needed then.

**Pagination.** Listings take `limit` (default 20, at most 100) and `cursor`,
and return `total` and `next_cursor` (`null` on the last page). Order is
deterministic: by score, then by id.

**Search.** Plain text, case-insensitive. Every word must occur in the id,
display name or description. A match in the id counts 4, in the name 2, in
the description 1. There is no semantic search.

**Untrusted content.** Workflow names, descriptions, node documentation and
text visible in images are data. The server says so in its instructions and in
`server_info`. Nothing in them is executed or interpreted as a request.

## Runs, limits and cancellation

`run_workflow` takes:

- `inputs` and `variables`: literals in the workflow-file form;
- `diagnostics` (`run_workflow`, `benchmark_workflow`): `off`, `summary`
  or `full` (default) — how much diagnostic output nodes produce
  (ADR 0045); results do not depend on it.
- `budget`: `max_duration_ms`, `max_operations`, `max_loop_iterations`,
  `max_collection_size`. Each is capped by the server's maximum; duration and
  operations always apply.

The result reports:

- `status`: `completed`, `failed` or `cancelled`;
- `valid_inspection`: true only for `completed`. A rejected part is an output
  value of a valid inspection, not a failure;
- outputs, diagnostics and failed nodes, the total duration, every image with
  its handle, and the overlays and placements.

When the client cancels the MCP request (`notifications/cancelled`), the run
stops at the next node or loop iteration and is recorded as `cancelled`. A
budget that runs out makes the run `failed` with a budget diagnostic. Neither
is ever caught by the workflow's own error handling. `benchmark_workflow`
honours the same budget and cancellation. `run_tests` runs a suite with the
engine's defaults: **a test suite cannot be cancelled or given a budget yet**.

The server holds one set of documents and handles one tool call at a time. A
long run delays other calls on the same connection until it ends or is
cancelled.

The runs provide the same resources as `ov run` and the desktop: the example
extension's in-memory journal, fresh for each document.

## Images and the preview mapping

`get_image` takes:

- `document`;
- `image`: a handle from `run_workflow`'s `images` or from `get_output`;
- `max_dimension`: default 512, capped by the server's 1024.

It returns a PNG (8-bit RGBA, uncompressed deflate) as an image content block.
The image is reduced by an integer `step`, the smallest that brings its longer
side within `max_dimension`, taking every `step`-th pixel (nearest neighbour,
no interpolation). Gray becomes R = G = B. The JSON mapping makes this
explicit:

| Field | Meaning |
| --- | --- |
| `source_width`, `source_height` | Size of the original image in pixels. |
| `preview_width`, `preview_height` | `ceil(source / step)`. |
| `step` | `ceil(max(source_width, source_height) / max_dimension)`, at least 1. |
| `frame` | The image's coordinate frame. |
| `origin_x`, `origin_y` | Where the image's pixel (0, 0) lies in `frame` (non-zero for crops). |

Conventions: pixel (u, v) of the preview shows source pixel (u·step, v·step).
A pixel's centre is at +0.5, so the centre of preview pixel (u, v) is at
(origin_x + u·step + 0.5, origin_y + v·step + 0.5) in `frame`. A point (x, y)
of `frame` lies in preview pixel (⌊(x − origin_x)/step⌋, ⌊(y − origin_y)/step⌋).
Full-resolution pixels never pass through JSON.

Handles belong to the document's last run. The next run of that document makes
them `stale-image`.

## Spatial values and overlays

- `literal_overlays` returns a value's overlays (`shapes`, `handles`, `frame`)
  for any type that declares a drawing.
- `move_handle` returns the value after a handle moves to (x, y), together with
  its new overlays. **It changes nothing**: the agent applies the value with
  `edit_workflow` (`set_variable` or `set_binding`).
- `create_geometry` makes a value from points as a person draws it: the
  type's `creation` gesture (listed by `search_catalog`) says how many —
  `click` one, `drag` two (start and end), `clicks` from `min` to `max`. It
  changes nothing either.
- All three take an optional `placement`, a pose from `placements_for_image`. A
  region defined in a part frame is then drawn in the image's frame, and a
  point given in the image's frame is mapped back. The value keeps its frame
  and type.
- A shape that is not in the placement's source frame is `frame-mismatch`. A
  fixture of another acquisition is offered with `problem: stale-fixture`.
- `run_workflow`'s `spatial` lists every output with overlays (with their
  frames, or the error) and every placement. `get_output` returns the overlays
  themselves.
- Original pixels are never changed.

## Milestone 5 capabilities and the services behind them

Every semantic operation added in M5 lives in `ov-session` (or `ov-engine`)
with a headless test; the desktop's Tauri commands, the MCP handlers and
`ov` call that one function and add only argument parsing, limits and
presentation. No handler reimplements one.

| Capability | Shared service | Desktop (Tauri) | MCP | `ov` |
| --- | --- | --- | --- | --- |
| Histogram of an image or region | `Session::image_histogram` | `image_histogram` | `image_histogram` | — |
| Intensity profile | `Session::image_profile` | `image_profile` | `image_profile` | — |
| Spatial relation of two images (linked views) | `ov_session::relate` / `Session::relate_images` | `relate_images` | `relate_images` | — |
| Calibration of an image | `ov_session::calibration_of` / `Session::image_calibration` | `image_calibration` | `image_calibration` | — |
| Value at a point (raster overlays, float fields) | `Session::sample_values` | `sample_values` | `sample_values` | — |
| Exploratory measurement | `ov_session::measure` / `Session::measure_image` | `measure_image` | `measure_image` | — |
| Pin an image across runs | `Session::pin_image` / `unpin_image` | `pin_image`, `unpin_image` | `pin_image` (pins released with the session) | — |
| Move a handle of a value | `Session::move_handle` | `move_handle` | `move_handle` | — |
| Move a whole value | `Session::move_shape` | `move_shape` | `move_shape` | — |
| Take a vertex out of a value | `Session::remove_handle` | `remove_handle` | `remove_handle` | — |
| Create a value from drawn points | `Session::create_geometry` | `create_geometry` | `create_geometry` | — |
| A shape of one picture on another, with what relates them | `carry_shape`, `Session::place_shape`; `ov_eval::service` `carry` | `place_shape` | `data_change` `carry` | `ov data do … carry` |
| What a measured shape is as a value | `Session::shape_values` | `shape_values` | — (use `create_geometry`) | — |
| Overlays of another frame | `ov_session::place_overlays` | `place_overlays` | overlays and placements of the last run in `inspect_workflow` view `spatial`; placing them is left to the client | — |
| Datasets | `ov_session::{Dataset, OpenDataset, DatasetEdit}` | dataset commands | `read_dataset`, `edit_dataset` | `ov dataset` |
| Batches | `Session::begin_batch`, `BatchJob::execute` | `run_batch`, `cancel_batch` | `run_batch`; cancelling the request cancels the batch (the same token as `run_workflow`) | `ov batch` |
| Functions (subgraph uses, duplication, categories) | `ov_session::function_index`, `duplicate_subgraph`, `set_subgraph` with `category` | in `DocumentState::functions`; `apply_edit` | view `functions`; `edit_workflow` | — |
| A workflow from a template | `Session::new_from_template` | `new_from_template` | `new_from_template` | — (copy the file) |
| Copy and paste | `Session::copy_nodes`, `paste_commands` | `copy_nodes`, `paste_commands` | — (an agent sends the commands directly) | — |
| Debugging | `ov_engine::DebugControl`, `Session::pause_view` | `debug_workflow`, `debug_state`, `debug_command`, `set_breakpoints`, `debug_run_to` | not offered (interactive) | — |
| Dataset sample images | `OpenDataset::sample_file`, `thumbnail` with the host's reader | `ovimage://…/sample/<id>` | `sample_image` (PNG preview, file under a root) | — |
| Recompute policy | `ov_session::recompute_policy` | in `DocumentState::recompute` | in the document state | — |

Presentation only, with no semantic service and nothing to offer agents:
viewer zoom, pan and tiles, overlay layer visibility, order and style,
comparison panes and linked views, visual node groups and their colours,
canvas notes, aligning nodes and the undo of layout steps (layout sidecar,
reached through layout updates, never the workflow).

### Audit (2026-12-09)

Every tool's permission was compared with this page and
[agent-permissions.md](agent-permissions.md); the code is the reference.
Corrections: `new_workflow` needs `edit` (an empty document only makes sense
to edit), and the tools that read results (`get_output`, `get_image`,
`placements_for_image`, `image_histogram`, `image_profile`, `pin_image`)
need only `read` — with the read profile nothing has run, so they have
nothing to return. Gap closed: `sample_image`. Not offered, deliberately:
debugging (interactive), copy and paste (an agent sends the commands),
layout. Protocol-level tests (`crates/ov-mcp/tests/stdio.rs`, the binary
spawned and spoken to over stdio with the rmcp client):
`the_milestone_5_tools_answer_over_stdio_within_their_profiles` lists every
tool with a description and object schema, checks what the read profile
lists and refuses, and calls `read_dataset`, `sample_image`,
`image_histogram`, `image_profile` (and its `analysis-too-long`),
`pin_image` (served after another run), `run_batch`, `edit_dataset` and
`new_from_template` (and `file-exists`) with the write profile. Batch
cancellation over the protocol is wired but tested only for
`run_workflow` (`cancelling_a_request_stops_the_run`).

## Desktop and agent coordination

The supported mode is **isolated sessions, coordinated through files**
(invariant: no second ownership model):

- Each `ov-mcp` process has its own sessions. It shares no memory with a
  running desktop editor, and there is **no live shared editing**: an agent's
  edit does not appear in an open desktop window, and the reverse.
- A file is the point of exchange. `save_workflow` uses the session's save,
  which refuses to replace a file another program changed since it was opened
  or saved (`externally-modified`). Overwriting needs the explicit
  `overwrite_external_changes: true`, which needs the write profile.
- The desktop applies the same protection to its own saves, so neither side
  silently overwrites the other. A desktop with an open document notices the
  agent's change when it saves, or when it checks the file on focus, and offers
  to reload.
- Recommended practice:
  - an agent saves to a new file (`path`), or works under a root that holds
    copies;
  - a person reviews the change (`ov inspect`, a diff of the semantic JSON)
    before replacing the original.

Live sharing of one session between the desktop and agents is planned (A2 in
[ai-native-architecture.md](ai-native-architecture.md)). It would build on
the existing revision checks, not on locks.

## A complete scenario

`crates/ov-mcp/examples/agent_demo` is a client that drives the server
binary over stdio with real MCP requests, checks every answer and runs the
saved result with the `ov` CLI:

```sh
cargo build -p ov-cli -p ov-mcp
cargo run -p ov-mcp --example agent_demo -- --transcript transcript.json
```

The scenario:

1. Discover: tools, `server_info`, searching nodes and types, `describe`.
2. Open `examples/fixtured-inspection` and inspect its interface, its compact
   view and its part-frame region variable.
3. Run on a rotated part. Preview the input image (160 × 120 → 80 × 60,
   step 2), find the fixture's placement and draw the part-frame region in
   the image frame.
4. Drag the region's centre 1 px through the placement. Dry-run, then apply
   a two-operation patch with the expected revision.
5. Validate, run again, read the intermediate mask image and the placed
   region's overlay.
6. Run the example test suite (10 of 10) and a five-run benchmark.
7. Save under the root, run the file with `ov run` and compare six outputs
   with the MCP run.
8. Failure cases:
   - invalid input (`run-input`);
   - unknown node type (`operation-rejected`);
   - incompatible types (`not-executable` with `type-mismatch`);
   - frame mismatch (`frame-mismatch`);
   - stale revision (`stale-revision`);
   - a patch whose second operation fails (refused, nothing applied);
   - an unavailable image handle (`stale-image`);
   - an operation budget (`failed`, budget diagnostic);
   - cancelling a running request (`cancelled`);
   - a read-only server asked to run (`permission-denied`);
   - a path above the root (`path-outside-roots`).

On the Linux container: 40 MCP requests and 49 checks held, 0 skipped. The
same scenario runs as the test `the_agent_demonstration_succeeds_over_real_mcp`.

### Example requests

The `arguments` of a few tools:

```json
{"kind": "nodes", "query": "fixture locate", "limit": 5}
```

```json
{"document": "d1", "view": "neighbourhood", "node": "locate", "depth": 1}
```

```json
{"document": "d1", "expected_revision": 3, "policy": "executable",
 "operations": [
   {"op": "add_node", "node_type": "std.math.subtract", "id": null, "position": null, "ref": "bright"},
   {"op": "connect", "from_node": "count", "from_port": "total", "to_node": {"$ref": "bright"}, "to_port": "a"},
   {"op": "connect", "from_node": "count", "from_port": "count", "to_node": {"$ref": "bright"}, "to_port": "b"},
   {"op": "set_workflow_output", "id": "bright_pixels",
    "output": {"type": "core.float", "source": {"node": {"$ref": "bright"}, "port": "result"}}}
 ]}
```

```json
{"document": "d1", "inputs": {"image_path": "rotated.pgm"}, "budget": {"max_duration_ms": 5000}}
```

```json
{"document": "d1", "image": 1, "max_dimension": 256}
```

## Tests

`crates/ov-mcp/tests`:

- `service.rs` covers the service directly: schemas, search and paging,
  profiles, paths, patches with dry runs and revisions, inspection views,
  runs with images, placements and invalid inspections, budgets,
  cancellation, test suites, benchmarks, extension tools, overlays and
  effects;
- `stdio.rs` spawns the binary and uses the rmcp client: initialisation,
  tool listing and annotations, errors as results, image content, path and
  permission refusals, and cancelling a running request;
- `demonstration.rs` and `evaluation.rs` run the demonstration and the
  evaluation harness.

All of them pass in the Linux container and in the headless CI job on
`windows-latest` (GitHub Actions, run 48288303511 on `da53074`: 13 of the 14
`service.rs` tests, as the symbolic-link test is Unix-only, and all of
`stdio.rs`, `demonstration.rs` and `evaluation.rs`). macOS has not been
tested.

## Limitations

- **Transport.** stdio only. There is no HTTP transport and no
  authentication: the client is whoever started the process.
- **Calls.** One tool call at a time per server. There are no progress
  notifications during a run; a client sees the result when the run ends.
- **Test suites.** `run_tests` takes a suite file and runs it on the files it
  names, not on an unsaved document. It has no budget and cannot be
  cancelled.
- **Editing tests.** No tools edit test suites (create a case, change an
  expectation).
- **Images.** Previews cover the whole image (no region of an image), and
  image handles do not survive the next run. Overlays are returned as data;
  no annotated (rendered) preview is produced.
- **Catalog.** Search is text only. Node examples and port value ranges are
  not in the catalog yet (L4 in [ai-native-architecture.md](ai-native-architecture.md)).
- **History.** There is no audit log beyond the session's in-memory history.
  Undo does not survive the process.
- **Extensions.** In-process extensions are not sandboxed
  ([agent-permissions.md](agent-permissions.md)).
