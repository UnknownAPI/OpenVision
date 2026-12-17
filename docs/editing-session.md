# Editing session

Status: **implemented** in `crates/ov-session`. Tested headlessly in
`crates/ov-session/tests/session.rs`; no test needs a window.

`ov-session` is the layer between the engine and any interactive frontend. It
owns one open workflow and everything about editing it: commands, undo,
validation, layout, runs and image results. It depends on `ov-core` and
`ov-engine` only — not on Tauri, not on any extension — so the same API can
serve the desktop application, a future web service or a scripted test.

```
frontend ──commands──▶ Session ──▶ ov-engine (compile, execute)
         ◀──snapshots──        ──▶ files (*.ovflow.json, *.ovflow.layout.json)
```

The rule that shapes the API: **the frontend never holds a workflow of its
own.** It sends a command and receives a complete `DocumentState` snapshot.
There is nothing to keep in sync and no way for the two sides to disagree.

## The session

```rust
let mut session = Session::new(Arc::new(registry));
session.open(path)?;
session.apply(EditCommand::SetBinding { node, port, binding })?;
let state = session.state();        // workflow + layout + diagnostics + flags
let run = session.run()?;           // report + every node's outputs
session.save(None)?;
```

| Operation | Effect |
| --- | --- |
| `catalog()` | Extensions, types, node definitions and expression functions registered in the backend, and a description of the expression language (operators with precedence, literal and reference forms, keywords, limits). |
| `state()` | A `DocumentState` snapshot (see below). Validates the workflow. |
| `new_document()`, `open(path)`, `close_document()` | Replace the document. History, run results and images are dropped. |
| `save(path)` | Writes the workflow and the layout; `None` saves in place. A save to the document's own file is refused with `externally_modified` when another program changed the file since the session read or wrote it ([transactions.md](transactions.md#files-changed-by-other-programs)). |
| `save_overwriting(path)` | The same without that check: for an explicit decision to replace the changed file. |
| `disk_status()` | `unsaved`, `unchanged`, `modified` (with the hash of the file now) or `missing`. Read-only. |
| `reload()` | Replaces the workflow with what its file says now, as one change that undo reverts. |
| `apply(command)` | One semantic edit. All-or-nothing. |
| `transact(expected_revision, commands)` | Several edits as one change: one revision and one undo step, or — if any command is rejected — no change at all. Each command sees the result of those before it. With `Some(revision)` the batch is refused (`stale_revision`) unless the document is still at that revision; a client that edits from a state it read earlier passes it; the desktop application does, with every edit ([transactions.md](transactions.md)). |
| `apply_patch(patch)` / `check_patch(patch)` | A transaction as a versioned document with references to what it creates and a validation policy; `check_patch` evaluates it without changing anything ([transactions.md](transactions.md#patches)). |
| `connection_candidates(node, port, direction)` | The ports a connection from this port could end at, found as the compiler judges them on a copy (pairs alike are compiled once; `candidate_query` gives a copy to ask without holding the session). Read-only. |
| `insertion_offer(command)` | What the node that `command` would add finds in its graph: its id and definition, for each port the free ports it can be connected with, and the connections it fits into. A command that adds no node is refused (`adds-no-node`). Read-only. |
| `followers(subgraph, node)` | The node types that must be given something and take it from an output of `node`. Read-only. |
| `transact_moving(expected_revision, commands, subgraph, moves)` | `transact`, with new places of nodes of that graph in the same undo step: a node put between others, and those that made room. |
| `check_expression(target, text)` | What the compiler makes of `text` as the expression of an input port or of a variable: its type, the expected type, problems with positions, and what it reads. Tried on a copy; read-only. |
| `undo()`, `redo()` | Step through one history of semantic edits and deliberate layout changes. |
| `update_layout(update)` | Editor-only state (positions, collapsing, groups, notes, viewport, run values). Never touches the workflow. |
| `run()` / `begin_run()` + `finish_run()` | Execute the current workflow. |
| `cancel_run()` | Requests cancellation of the run in progress. |
| `last_run()` | The stored `RunView`, if any. |
| `image(handle)` | The image behind a handle of the last run. |

### DocumentState

`path`, `revision`, `results_revision` (the last one that can have changed what
a run gives: names, descriptions and arrangement do not), `dirty`, `layout_dirty`, `can_undo`, `can_redo`, the
whole `workflow`, the whole `layout`, the `diagnostics` of validating the
current workflow, `valid` (no error diagnostics), `layout_warning`,
`node_types` (the concrete types the compiler resolved for every node's ports
and type parameters, and the type of every expression bound to a port),
`variable_expressions` (the type of every variable's source expression),
`definitions` and `bodies` of the structured operations, `body_choices`
(for each of them the optional roles it could be given or left without,
and the type of its case values: what `set_body` accepts), `interface` (every
input and output in the order and the sections it is shown in) and
`migrated_from` (set while a file upgraded from an
older format has not been saved).

A snapshot of a typical workflow is a few kilobytes. Sending all of it after
every operation is a deliberate trade of bytes for the absence of a
synchronisation protocol ([ADR 0008](adr/0008-editing-session.md)).

## Edit commands

`EditCommand` is a tagged enum (`"op"` in JSON):

| `op` | Fields |
| --- | --- |
| `add_node` | `node_type`, optional `id`, optional `position` |
| `remove_nodes` | `nodes` — also removes their connections and published outputs |
| `set_binding` | `node`, `port`, `binding` (`null` restores the default). An expression is the binding `{"expression": "<text>"}` ([expressions.md](expressions.md)) |
| `connect` | `from_node`, `from_port`, `to_node`, `to_port` |
| `disconnect` | `node`, `port` |
| `set_type_argument` | `node`, `param`, `type` (`null` leaves the parameter to inference) |
| `set_workflow_input` / `remove_workflow_input` | `id`, `input` |
| `set_workflow_output` / `remove_workflow_output` | `id`, `output` |
| `rename_workflow_input` / `rename_workflow_output` | `id`, `to` — changes the identifier and everything in the workflow that names it, including the nodes that run a function ([transactions.md](transactions.md#renaming-an-input-or-output)) |
| `arrange_interface` | `interface` — the order and the sections in which inputs and outputs are shown ([ADR 0084](adr/0084-interface-arrangement.md)). Refused with `unknown-input`, `unknown-output` or `arranged-twice`; what is left out follows alphabetically |
| `set_variable` | `id`, `variable` — declares or replaces a variable ([variables.md](variables.md)) |
| `remove_variable` | `id` — also removes every node input bound to it |
| `set_metadata` | `name`, `description` |
| `insert_node` | optional `id`, `node` (as in the file: of a `type` or a `call`), optional `position` |
| `set_order` | `node`, `after` — the nodes it must run after |
| `set_subgraph` / `duplicate_subgraph` / `remove_subgraph` | `id`, `name`, `description` / `from`, `to`, `name` / `id` ([subgraphs.md](subgraphs.md#editing)) |
| `within` | `subgraph`, `command` — a graph command applied inside a subgraph |
| `replace_node` | `node`, `with` — replaces what a node is and its bindings, keeping id, position and references ([control-flow.md](control-flow.md#editing)) |
| `set_body` | `node`, `role` (`"then"`, `"else"`, `"body"`, `"fallback"`, `"default"` or `{"case": <value>}`), `subgraph` — the subgraph a structured operation runs in that role; `null` leaves an optional role empty or removes a case; a new case value adds one. Refused with `invalid-body` (unknown role, a required role left empty, a case that does not exist), `invalid-case` (a value not of the matched type), `unknown-subgraph` |
| `add_operation` | `operation`, `within`, optional `id`, optional `position` — an `if`, `match`, `for_each`, `repeat` or `try` together with new subgraphs |
| `rename_variable` | `id`, `to` — changes the identifier and every binding, expression and `set` node that names it ([transactions.md](transactions.md#renaming-a-variable)) |
| `extract_subgraph` | `nodes`, `subgraph`, optional `name`, `description`, `node`, `within` — moves nodes into a new subgraph and calls it in their place ([transactions.md](transactions.md#extracting-a-subgraph)) |

Every `EditError` has a stable `code()`
([transactions.md](transactions.md#errors)).

Commands are checked for *structural* sense — the node exists, the port
exists on that node type, an identifier is well formed — and rejected with an
`EditError` otherwise, leaving the document untouched. They are **not**
required to leave the workflow valid: connecting incompatible ports succeeds
and produces a `type-mismatch` diagnostic, exactly as it would in a file
loaded from disk. An editor must be able to pass through invalid states.

### Checking an expression while it is edited

`check_expression` answers with an `ExpressionCheck`: `valid`, `ty` (the type
of the expression in that place, if it type-checks), `expected` (the type the
port or variable requires, if known), `problems` and the `variables`,
`inputs` and `nodes` the text reads. Each problem has the diagnostic `code`
and `message` and, when it concerns part of the text, `start`/`end` in UTF-16
code units (what a JavaScript string and a text area count in) plus a
one-based `line` and `column`.

It applies the binding to a copy of the workflow and runs the ordinary
compiler, so the answer is exactly what `state()` would report after the
edit, including a cycle the expression would close. An expression with
problems can still be stored: like any other binding it is then a diagnostic
of the document, not a refused command.

## Revisions, dirtiness and undo

- `revision` increases by one on every semantic change, including undo and
  redo. A command that changes nothing (binding a port to the value it
  already has) changes neither the revision nor the history.
- `dirty` means *the workflow differs from the file*. It is a comparison with
  the last saved content, not a flag: undoing back to the saved state makes
  the document clean again.
- Undo is snapshot based: each step stores the previous workflow. History is
  bounded (200 steps). Redo is cleared by a new edit.
- Moving nodes, collapsing one, groups and notes (`SetComment`) are steps
  of the same history ([ADR 0031](adr/0031-layout-undo-and-canvas-notes.md));
  the viewport and run values are not. Layout steps never change the
  revision. Positions of nodes deleted and restored by undo are kept.

## Copy and paste

`Session::copy_nodes(subgraph, ids)` returns a `Fragment`: the node
instances, unchanged, and their canvas positions. `paste_commands(subgraph,
fragment, offset)` turns a fragment into ordinary `EditCommand`s for a graph
— `insert_node` per node, then `replace_node` for nodes that read other
pasted nodes — wrapped in `within` for a subgraph. Neither changes the
session: the caller applies the commands as one batch, so a paste is one
revision and one undo step, validated like any other edit.

- Every pasted node gets a fresh id: its own if free, else `<id>_2`, `<id>_3`, ….
- Connections, ordering (`after`) and expression references between pasted
  nodes follow the new ids; expressions are rewritten with
  `rewrite_expression`, never by text replacement.
- A reference to a node outside the fragment is kept when that node exists
  in the target graph and dropped otherwise (the port is then unbound and
  diagnosed like any unbound port).

## Layout sidecar

Editor state lives next to the workflow: `name.ovflow.json` →
`name.ovflow.layout.json`. See [project-format.md](project-format.md) for the
file. `LayoutUpdate` (`"op"`): `move_nodes`, `set_viewport`, `set_collapsed`,
`set_run_input`, `set_run_variable`, `set_group` (`id`, `group`: a
`NodeGroup` with `label` and `nodes`, or `null` to remove it), and `within`
(`subgraph`, `update`) for `move_nodes`, `set_viewport`, `set_collapsed` and
`set_group` on the canvas of a subgraph. `set_group` keeps only nodes the
graph has (a group left empty is removed) and cuts labels at 200 characters;
like every layout update it changes neither the revision nor the history.
Groups being layout is what makes them unable to change execution:
`node_groups_are_layout_and_never_change_what_the_workflow_computes`.

- Opening a workflow without a layout generates positions from the graph
  (columns by dependency depth).
- An unreadable layout, or one with a different `format_version`, is ignored
  with a `layout_warning`; the workflow still opens. The file is overwritten
  on the next save.
- Entries for nodes that no longer exist are dropped when saving.
- Saving writes each file only if its content changed, so moving a node never
  modifies the workflow file.

`run_inputs` in the layout are the values the editor supplies for workflow
inputs when running, `run_variables` those it supplies for configuration
variables in place of their defaults. They are editor conveniences, not part
of the workflow. A value that does not fit its declared type is refused when
a run starts (`run_input`, `run_variable` errors).

## Running

`run()` compiles, executes and stores the result. For frontends that must not
block, the same thing is available in three steps:

```rust
let job = session.begin_run()?;     // under the session lock: compile, snapshot inputs
let outcome = job.execute();        // no lock held: may take long
let view = session.finish_run(outcome)?; // under the lock again
```

While a job executes, the session stays available for edits, layout changes
and `cancel_run()`. A run records the `revision` it was computed from; if the
workflow was edited meanwhile the result is still returned and the frontend
shows it as out of date. If a *different document* was opened meanwhile,
`finish_run` returns `Superseded` and the result is discarded.

A workflow with validation errors is not executed: `begin_run` returns
`Invalid` with the diagnostics.

`RunView` contains the engine's `ExecutionReport` and, in addition,
`node_outputs`: the value summary of **every** output of every executed node,
published or not. This is what lets an editor show intermediate results. The
engine reports them through its `RunObserver` hook. `nested_outputs` holds
the same for nodes inside the subgraph runs the report kept, keyed by the
path through `NodeReport::nested`: node id and run index alternating, then
the node id (`call/0/load`, `rows/2/cells/0/add`). Every output view also
carries the value's `overlays` (how it is drawn over an image of its frame,
from the type's registered overlay) or an `overlay_error`.

### Debug runs

`RunRequest::debug` attaches an `ov_engine::DebugControl` to the run
([debugging.md](debugging.md)). The job executes as any other; while it
waits at a breakpoint or step, `Session::pause_view(control.paused())`
presents the pause as a `PauseView` (node, frames, values as
`OutputView`s with image handles, variables). Each call releases the
images of the previous pause view; `finish_run` releases the last ones.

### Overlays and handles

`literal_overlays(type, literal, placement)` draws a constant;
`move_handle(type, literal, handle, x, y, placement)` returns the constant
with one handle moved, checked against the type's invariants. Neither
changes the document: a frontend applies the result with `SetBinding` (or
`SetVariable`), so a drag is one revision and one undo step
([ADR 0025](adr/0025-overlays-and-handles.md)).

`move_shape(type, literal, from, to, placement)` moves the whole value, from
under one point to under another: by its `move` handle when it has one, else
by the mapping its type registered (`OverlayDefinition::with_mapping`), so a
polygon moves as well. `remove_handle(type, literal, handle)` takes out what a
handle stands for, a vertex, where the type allows it
(`OverlayDefinition::with_removal`).

With a `Placement` (a fixture or transform of the last run, from
`OutputView.placement`), the constant is drawn in the frame the placement
maps to and (x, y) is a point of that frame: it is mapped back first, so the
constant keeps its own frame. `placements_for(image, frame)` lists the
run's placements from `frame` to the frame of an image, with a
`stale-fixture` problem for one found in another acquisition. A shape that
is not in the placement's `from` frame fails with kind `placement` and a
`frame-mismatch` diagnostic. `ImageInfo.source` names the acquisition of an
image.

## Images

Image values never enter a snapshot. A `RunView` carries, for each image
output, an `ImageInfo { handle, width, height, format }`; the pixels stay in
the session's `ImageStore` and are fetched separately by handle.

- **Lifetime:** handles are valid from the end of the run that produced them
  until the next run finishes, or the document is replaced.
- **Staleness:** handle numbers are never reused within a session. A stale
  handle resolves to an error, never to a different image.
- **Memory:** the store holds the images of the last run. They are
  reference-counted views of the buffers the nodes produced — storing them
  copies no pixels — and are all released when the next run completes.
- **Pinned images:** `pin_image(handle, label)` keeps an image of the last
  run beyond later runs under a new handle of its own (`PinnedImage`, no
  pixel copy); `unpin_image` releases it, `pinned_images` lists them. At
  most `MAX_PINNED_IMAGES` (16) and `MAX_PINNED_BYTES` (1 GiB), otherwise
  `pin_limit`. Pins are released when the document is replaced or closed.
- **Analysis:** `image_histogram(handle, region)` and
  `image_profile(handle, from, to)` compute histograms and intensity profiles
  from the source pixels of a run or pinned image (`ov_session::analysis`).

`encode_preview(image, max_dimension)` turns an image into the binary preview
format a frontend draws; see [desktop.md](desktop.md#image-transport).

## Recomputation

`DocumentState::recompute` (`ov_session::recompute_policy`) says whether a
frontend may run the document again by itself after a change. It is derived
from what nodes declare and from the workflow, never from type ids, and is
conservative: automatic recomputation is allowed only when no node of the
workflow or its subgraphs is `stateful` or has `side_effects` and there is
no state variable. Each reason it may not is a `RecomputeBlocker` with a
code (`stateful-node`, `side-effect-node`, `state-variable`), message and
place. Resources the host offers do not block by themselves: a node that
acts on one must declare `side_effects`, which blocks, and the engine
enforces it (a node without the declaration is refused the resource with
an `internal` error; [state-and-effects.md](state-and-effects.md#resources)).
Capabilities left at their default (`PURE`) therefore never make an
effect automatic: they make it fail.
Until 2026-12-09 any resource blocked (`host-resources`); the desktop always
offers the example journal, so automatic recomputation never ran there,
which `e2e/compare.mjs` found.
A node that is only not deterministic (`std.image.load` reads a file) does
not block: running it again does no harm and gives the current answer.

Results that no longer describe the document are recognisable and never
silently replace newer ones:

- `DocumentState::inputs_revision` counts changes of run inputs, run
  variables and resources; a `RunView` carries the `revision` and
  `inputs_revision` it was computed from. Either differing means the run
  is out of date.
- Every run the session begins makes the one in progress obsolete: the
  older run is cancelled, and `finish_run` refuses its outcome with
  `superseded` (also when it arrives first), so only the latest run's
  result is stored. A frontend treats `superseded` as expected, not as an
  error.

The desktop's toolbar switch *on change* runs the workflow about 300 ms
after the last of a burst of edits or run-input changes, when the policy
allows it (otherwise the switch is disabled and its tooltip names the
blockers); a change during a run starts a new run that replaces it. There
is no caching and no partial recomputation: every run computes the whole
workflow.

## Datasets and batches

`Session::begin_batch` runs the current workflow over samples of a dataset
without changing the document or its last run; see
[datasets.md](datasets.md).

## Errors

Every failing operation returns a `SessionError`. `ErrorView::from(&error)`
is its serializable form: a stable `kind` (`edit`, `invalid_workflow`,
`workflow_file`, `run_input`, `instantiate`, `no_path`, `layout_write`,
`nothing_to_undo`, `nothing_to_redo`, `stale_image`, `superseded`,
`overlay`, `placement`, `analysis`, `pin_limit`, `dataset`, `batch`; `superseded` is a run replaced by a newer one or by another document), a
human-readable `message` and any `diagnostics`.

## Generated TypeScript types

With the `ts` feature, every type that crosses the boundary derives
`ts_rs::TS`. The definitions in `apps/desktop/src/lib/bindings` are generated,
checked in, and verified in CI:

```sh
cargo test -p ov-session --features ts export_bindings
```

## Not implemented

- Several documents in one session (one `Session` per document is the
  intended model).
- Undo for layout changes; grouping of several commands into one undo step.
- Copy and paste, node renaming, annotations and visual groups.
- Progress events during a run (the `RunObserver` hook exists in the engine;
  the session does not forward it yet).
- File watching and merge of external changes.
