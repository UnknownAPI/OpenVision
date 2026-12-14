# Transactions, patches and refactorings

How several edits are applied as one change, how a program writes such a
change without knowing the identifiers the session will generate, and the
two refactorings that rewrite references.

Decision record: [ADR 0020](adr/0020-patches-and-transactions.md).
Tests: `crates/ov-session/tests/transactions.rs`,
`references_are_rewritten_in_place_and_nothing_else_changes` (`ov-expr`),
`apps/desktop/e2e/subgraphs.mjs` (extraction in the application).

From the command line a patch is applied with `ov patch`
([machine-interface.md](machine-interface.md#changing-a-workflow-ov-patch)).

## Transactions

`Session::transact(expected_revision, commands)` applies edit commands
([editing-session.md](editing-session.md#edit-commands)) to a copy of the
workflow, each seeing the result of those before it.

- **Atomic.** If a command is rejected, the copy is dropped: the workflow,
  the layout, the revision and the undo history are what they were.
- **One revision, one undo step.** Undo restores the workflow exactly as it
  was before the transaction; redo applies all of it again.
- **Revision check.** With `expected_revision`, the transaction is refused
  (`stale_revision`) unless the document is still at that revision. The
  desktop application sends the revision it shows with every edit; when it
  is refused it loads the current document and tells the user.
- **Intermediate states** need not be valid workflows. Commands check that
  what they name exists; whether the result makes sense is judged at the
  end, by the policy of the patch (below) or, for `transact`, not at all:
  the result may be a draft with diagnostics.

`Session::apply(command)` is a transaction of one command.

## Patches

A patch is a transaction as a document.

```json
{
  "format": "openvision.patch",
  "format_version": 1,
  "expected_revision": 12,
  "policy": "executable",
  "description": "y = x * 2 + 1",
  "operations": [
    { "op": "add_node", "node_type": "std.math.multiply", "id": null, "position": null, "ref": "product" },
    { "op": "add_node", "node_type": "std.math.add", "id": null, "position": null, "ref": "sum" },
    { "op": "set_binding", "node": { "$ref": "product" }, "port": "a", "binding": { "input": "x" } },
    { "op": "set_binding", "node": { "$ref": "product" }, "port": "b", "binding": { "const": 2.0 } },
    { "op": "connect", "from_node": { "$ref": "product" }, "from_port": "result",
      "to_node": { "$ref": "sum" }, "to_port": "a" },
    { "op": "set_binding", "node": { "$ref": "sum" }, "port": "b", "binding": { "const": 1.0 } },
    { "op": "set_workflow_output", "id": "y",
      "output": { "type": "core.float", "source": { "node": { "$ref": "sum" }, "port": "result" } } }
  ]
}
```

| Field | |
| --- | --- |
| `format`, `format_version` | `openvision.patch`, 1. Another version is refused (`unsupported-version`) |
| `expected_revision` | optional; the revision of the session the patch was written against |
| `expected_content_hash` | optional; the content hash of the workflow it was written against — the guard for a file, which has no revision ([machine-interface.md](machine-interface.md#content-hash)) |
| `policy` | **required**: `structural` or `executable` (below) |
| `description` | optional, for people |
| `operations` | edit commands exactly as the session takes them, in order |

An operation is an `EditCommand` — there is no second set of operations for
programs. A patch changes the workflow only; positions on the canvas are
layout and are not part of it (a `position` an `add_node` carries is where
the editor will draw the node).

### References

An operation that creates a node may name it: `"ref": "<name>"`
(lower-case letters, digits, `_`). A later operation writes
`{"$ref": "<name>"}` wherever the identifier belongs. For `add_operation`,
`{"$ref": "<name>.<role>"}` is the subgraph created for that role
(`guard.body`, `guard.fallback`); for `extract_subgraph` the name is the
call.

- A reference is defined once and before it is used (`duplicate-reference`,
  `unknown-reference`); an operation that creates no node cannot define one
  (`nothing-to-reference`).
- References are replaced in the JSON of the operation, not inside the
  text of an expression: an expression that has to name a new node needs
  that node to be given an explicit `id`.
- The outcome lists the identifier every reference stands for (`resolved`).

### Validation policies

| Policy | The patch is committed when | Use |
| --- | --- | --- |
| `structural` | every operation is accepted | building a workflow in steps: the result may be a draft with errors, and says so (`executable: false`, `diagnostics`) |
| `executable` | every operation is accepted **and** the result compiles without errors | changing a workflow that is meant to run |

The policy has no default. A program has to say whether a draft is
acceptable; a draft is never taken for a workflow that can run, and a
session refuses to run one in any case (`invalid_workflow`).

### Outcome

`Session::apply_patch(&patch)` and `Session::check_patch(&patch)` return a
`PatchOutcome`:

| Field | |
| --- | --- |
| `schema`, `schema_version` | `openvision.patch-result`, 1 |
| `applied` | whether this call changed the document |
| `dry_run` | whether it was `check_patch` |
| `changed` | whether the patch changes the workflow at all |
| `policy` | the policy of the patch |
| `revision_before`, `revision` | the revision before and with the patch |
| `content_hash_before`, `content_hash` | the content hash before and with the patch |
| `resolved` | reference → identifier |
| `changes` | see below |
| `diagnostics` | diagnostics of the resulting workflow |
| `executable` | whether the result compiles without errors |

`changes` compares the workflow before and after: `nodes_added`,
`nodes_removed`, `nodes_changed` (as paths: `node` or `subgraph/node`),
`subgraphs_added` / `_removed` / `_changed`, `inputs_changed`,
`outputs_changed`, `variables_changed`, `metadata_changed`, and `affected`:
the nodes of the result whose value may differ — those added or changed,
those that run a subgraph that changed, and everything that depends on one
of them through a binding, a variable or an ordering.

### Dry run

`check_patch` takes the session by shared reference: it evaluates the patch
on a copy and reports the same outcome `apply_patch` would, including the
resolved identifiers and the revision the document would have. Nothing of
the session changes and nothing is executed — a dry run does not run the
workflow, so no node has an effect.

A dry run fails exactly as the application would
(`a_patch_that_fails_leaves_the_document_unchanged`).

### Errors

`PatchError::code()`; `view()` gives code, message, the index of the
operation (from 0), for `operation-rejected` the code of the edit error,
and for `not-executable` the diagnostics. In every case the document is
unchanged.

| Code | |
| --- | --- |
| `invalid-patch` | not JSON, or a field is missing or unknown |
| `wrong-format`, `unsupported-version` | not a patch of this version |
| `stale-revision` | the document is not at `expected_revision` |
| `stale-content` | the workflow does not have `expected_content_hash` |
| `invalid-reference-name`, `duplicate-reference`, `unknown-reference`, `nothing-to-reference` | see References |
| `invalid-operation` | an operation is not an edit command |
| `operation-rejected` | the session rejected an operation; `reason` is the code of the edit error |
| `not-executable` | policy `executable` and the result has errors |

Edit errors (`EditError::code()`): `unknown-node-type`, `duplicate-node`,
`unknown-node`, `unknown-input-port`, `unknown-output-port`,
`unknown-type-parameter`, `unknown-input`, `unknown-output`,
`unknown-variable`, `duplicate-variable`, `duplicate-interface`,
`arranged-twice`, `not-renamable`, `unknown-subgraph`,
`duplicate-subgraph`, `subgraph-in-use`, `unknown-operation`,
`not-extractable`, `not-a-graph-command`, `invalid-id`.

### Determinism

The same patch applied to the same workflow gives the same workflow, the
same generated identifiers and the same file
(`a_patch_creates_and_connects_nodes_without_knowing_their_ids`).

## Extracting a subgraph

```json
{ "op": "extract_subgraph", "nodes": ["scale", "offset", "shifted"],
  "subgraph": "prepare", "name": "Prepare", "node": null, "within": null }
```

Moves the nodes into a new subgraph `prepare` and puts one call of it in
their place. `within` is the subgraph whose graph they are in (`null`: the
workflow's own); `node` is the id of the call (default: the id of the
subgraph, numbered if taken).

1. **Incoming.** Everything a selected node reads from outside the
   selection — the output of another node, an input or a variable of the
   graph, through a binding or inside an expression — becomes an input of
   the subgraph, one per source, with the type the compiler resolved and
   the description of the input or variable. The call binds it to the
   original source.
2. **Outgoing.** Every output of a selected node that is read outside —
   by a binding, an expression, the source of a variable or a published
   output — becomes an output of the subgraph, and the readers are pointed
   at the call.
3. **Inside** nothing changes: the nodes keep their identifiers, their
   connections and orderings among each other, and their arrangement on
   the canvas. Expressions are rewritten only where a name changes
   (`$scale.result + gain` becomes `$scale.result + @gain`).
4. **Order.** What a selected node had to run after, the call runs after;
   what had to run after a selected node runs after the call.
5. **Names** of the new ports: the name of the source port, input or
   variable; if taken, `<node>_<port>`, then numbered.

The result is compiled. The extraction is refused (`not-extractable`), and
as part of a transaction nothing changes, when

- no node is selected, or a selected node is a `set` (state belongs to the
  graph that declares it);
- the type of a value that crosses the boundary is not known (a node with
  unresolved errors), or an expression involved does not parse;
- a node outside the selection lies between selected nodes — the call
  would have to run both before and after it;
- a workflow without errors would have one afterwards.

Also refused: a subgraph id that exists (`duplicate-subgraph`), a call id
that a remaining node has (`duplicate-node`).

It is one undo step. Undo restores the workflow and the nodes are where
they were on the canvas.

Limits: a selected node that reads a state variable gets the value the
variable has when the call starts, as an input; where a node between two
selected nodes writes that variable, the extraction is refused as a cycle.
Subgraph variables are not created: constants and configuration the nodes
read arrive as inputs. There is no inverse operation (inlining a call).

In the desktop editor: select nodes, type an identifier into the field for
new subgraphs in the library, and use *Extract selection into subgraph*.

## Renaming a variable

```json
{ "op": "rename_variable", "id": "gain", "to": "factor" }
```

Changes the identifier of a variable and every binding, expression (of
nodes and of other variables) and `set` node that names it; inside a
subgraph through `within`. The value an editor runs a configuration
variable with follows. Refused when `to` exists (`duplicate-variable`).

## Renaming an input or output

```json
{ "op": "rename_workflow_input", "id": "limit", "to": "width_limit" }
```

Rewrites bindings and expressions. Inside a function (`within`) it also rewrites the
nodes that run it: their bindings, what reads their outputs, and the names a loop
carries, counts or stops by. A branch that shares an input name with another keeps the
port for that other one. Refused with `duplicate-interface` when `to` exists, and with
`not-renamable` where a node would get other ports than the renamed one: branches of
one node have to publish the same outputs.

Changing an identifier is a breaking
change for whoever supplies the variable from outside (`ov run --var`, `--input`). To
change what is displayed, set `name` with `set_variable`.

## Files changed by other programs

A workflow file can be edited by several programs: the desktop
application, `ov patch`, a text editor, a version-control checkout. They
share no process, so OpenVision coordinates them through the file itself,
optimistically:

1. **Every writer knows what it read.** The editing session records the
   hash of the file's bytes when it opens, saves or reloads it
   (`fnv1a64:…`, `ov_engine::file_hash`). `ov patch` reads the file
   and, with `--expect-hash`, compares its content hash with the one the
   caller based the patch on.
2. **Every writer checks immediately before writing.** An ordinary save
   (`Session::save`) to the document's own file is refused with
   `externally_modified` (`SessionError::ExternallyModified`, with the
   expected and the actual hash) when the file is not what the session
   last read or wrote; nothing is written. `ov patch` reads the file again
   before writing and refuses (`file-changed`) if it changed meanwhile.
3. **Every writer replaces the file whole.** The text goes to a temporary
   file next to it, which then takes its place by a rename
   (`ov_engine::write_replacing`, used by `Workflow::save`, the session
   and `ov patch`). A reader sees the old file or the new one, never half
   of one.
4. **Replacing a changed file is an explicit decision.**
   `Session::save_overwriting` (the desktop's *Overwrite*) writes without
   the check.

The desktop asks the session (`disk_status`) whenever its window gets the
focus. A changed file is reloaded at once if the window has no unsaved
changes, with a notice. With unsaved changes it shows a banner — *Reload*,
*Overwrite*, *Keep editing* — and an ordinary save shows the same banner.
*Reload* (`Session::reload`) replaces the workflow with the file's version
as **one undoable change**: undo brings back what was shown, including the
unsaved edits, so reloading loses nothing. After a reload the session has
seen the file, so saving the restored version is no longer refused — the
person has made the choice with both versions in front of them.

Limits, stated plainly:

- The check and the rename are two steps. A program that writes between
  them loses its change. There is no file lock and no cross-process
  compare-and-swap; a lock file is possible later but helps only programs
  that honour it.
- Detection happens on focus and on save; the application does not watch
  the file. A change made while the window keeps the focus is noticed at
  the next save.
- The hash is not cryptographic: it detects accidental change, not
  tampering, and records nothing about who changed the file.
- The layout sidecar is not checked: it holds positions only, and the
  last writer wins.
- Live shared sessions, where several clients edit one document through
  one session, are planned with the agent-access milestone.

Tests: `a_file_changed_by_another_program_is_not_overwritten_by_an_ordinary_save`,
`a_deleted_file_is_saved_again_and_save_as_is_not_a_conflict`
(`crates/ov-session/tests/session.rs`),
`a_patch_applied_by_ov_is_not_silently_overwritten_by_a_session_save`
(`crates/ov-cli/tests/cli.rs`, with the real `ov patch`), and
`src/lib/state/disk.test.ts` in the desktop.

## Not implemented

- Inlining a call (the inverse of extraction).
- Renaming nodes, inputs, outputs or subgraphs with their references.
- References to things other than created nodes and the subgraphs created
  with them.
- A patch from a diff of two workflow files.
- Live coordination between a patch applied to a file and a document
  open in the desktop application: the file is checked on focus and on
  save (see above), not watched.
