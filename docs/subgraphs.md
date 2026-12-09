# Subgraphs

A **subgraph** is a named graph with a typed interface, stored in the
workflow that uses it. A node **calls** it: the node's ports are the
subgraph's inputs and outputs, and executing the node runs the subgraph's
graph once. The design and the alternatives considered are in
[ADR 0019](adr/0019-structured-execution-model.md).

Everything on this page is implemented and tested
(`crates/ov-engine/tests/subgraphs.rs`, `crates/ov-session/tests/subgraphs.rs`,
`crates/ov-cli/tests/cli.rs`, `apps/desktop/src/lib/panels/subgraphs.test.ts`,
`apps/desktop/e2e/subgraphs.mjs`) unless it is listed under
[Not implemented](#not-implemented).

## In the workflow file

```json
{
  "format": "openvision.workflow",
  "format_version": 4,
  "name": "Scaled",
  "inputs":  { "value": { "type": "core.float", "default": 1.5 } },
  "outputs": { "result": { "type": "core.float", "source": { "node": "again", "port": "y" } } },
  "subgraphs": {
    "scale": {
      "name": "Scale",
      "description": "Multiplies by a factor.",
      "category": "Arithmetic",
      "inputs":  { "x": { "type": "core.float" },
                   "factor": { "type": "core.float", "default": 2.0 } },
      "outputs": { "y": { "type": "core.float", "source": { "node": "times", "port": "result" } } },
      "variables": {},
      "nodes": {
        "times": { "type": "std.math.multiply", "type_version": 1,
                   "inputs": { "a": { "input": "x" }, "b": { "input": "factor" } } }
      }
    }
  },
  "nodes": {
    "first": { "call": "scale", "inputs": { "x": { "input": "value" } } },
    "again": { "call": "scale", "after": ["first"],
               "inputs": { "x": { "connection": { "node": "first", "port": "y" } },
                           "factor": { "const": 10.0 } } }
  }
}
```

- A subgraph has the same parts as a workflow: `inputs`, `outputs`,
  `variables`, `nodes`. Its id (`SubgraphId`) follows the identifier rules of
  every other id and is never derived from its name.
- A node has either `type` (a registered node type) or exactly one
  operation — `call` (a subgraph of the same workflow), `if` or `match`
  ([control-flow.md](control-flow.md)) — never both. A node with `call` has no `type_version`
  and no `type_args`.
- `after` lists nodes of the same graph that must have run successfully
  before this one, in addition to what its inputs imply. Any node may have
  it. A predecessor that failed or was skipped skips the node. An unknown
  predecessor is `unknown-predecessor`; a cycle through `after` is `cycle`.
- Subgraphs are not nested lexically: all of them are declared at the top of
  the workflow and may call each other.

## Typing

The compiler derives a node definition for every call from the interface of
the subgraph: one input port per subgraph input (with its default), one
output port per subgraph output, the subgraph's name and description. A
subgraph's optional `category` (`/`-separated, like `Measurement/Regions`)
says where a library lists it as a function; it never affects a run. From
there a call is checked like any node — bindings, defaults, implicit
conversions, `missing-input`, `unknown-input-port`, `type-mismatch`,
`$node.port` in expressions. Changing the interface of a subgraph therefore
produces ordinary diagnostics at the nodes that call it.

The derived definitions are part of the compile result
(`CompileResult::definitions`, per subgraph in `CompileResult::subgraphs`)
and of `DocumentState`, so a frontend draws a call with the same code as a
registered node. Their id is `core.call`. It names the kind of operation; it
is not a registered node type and cannot be used as `type`.

Subgraph interfaces are concrete: a subgraph cannot have type parameters.

A call is one of several structured operations. The ones that choose between
subgraphs are in [control-flow.md](control-flow.md).

## Scope

A subgraph is closed. Inside it

- `@name` and `{"input": …}` read the subgraph's own inputs,
- a variable name reads the subgraph's own variables,
- `$node.port` and connections reach nodes of the same subgraph only.

Nothing of the calling graph is visible, and nothing inside is visible to
the caller except the declared outputs. The same node id may be used in
several graphs.

A subgraph may declare `constant` and `execution` variables. A
`configuration` variable is set by whoever runs the workflow and has no
meaning inside a subgraph: declaring one there is `invalid-variable`.

## Recursion

A subgraph must not run itself, directly or through other subgraphs. Every
subgraph on such a cycle gets `recursive-subgraph`; none of them is given a
plan, so the workflow does not run. A call of a subgraph that does not exist
is `unknown-subgraph`.

## Execution

Each call node owns its own instance of the subgraph: the nodes inside are
created per call site. A stateful node inside a subgraph called from two
places has two independent states, both kept across runs until
`Executor::reset()`, which resets nested instances too.

When the call node executes, the subgraph's steps run in plan order on the
same thread:

- An output of the subgraph that is invalid — a node it depends on failed —
  fails the call. The error is the one of the node that failed first, with
  its place added to `NodeError::path`, a list of frames
  (`subgraph`, optional `iteration`, `node`) from the outermost call inwards.
  `ov run` prints it as `(in wrap/inner/check/positive)`.
- Cancellation is checked before every nested node. A cancelled nested run
  fails the call with kind `cancelled` and the whole run ends `cancelled`.
- A panic of a node inside a subgraph is contained exactly like one at the
  top ([ADR 0017](adr/0017-panic-containment.md)): the call fails with kind
  `internal`, the path names the node.

### Budgets

`RunOptions::budget` bounds a run. All limits are checked by the engine, not
by nodes.

| Limit | Default | Meaning |
| --- | --- | --- |
| `max_call_depth` | 64 | how deep calls may nest at run time |
| `max_operations` | none | how many nodes may execute in one run, nested ones included |
| `max_duration` | none | wall time after which no further node starts |
| `max_loop_iterations` | none | how many iterations all loops of the run may execute together ([control-flow.md](control-flow.md#loops)) |
| `max_collection_size` | none | the longest list a loop may go through and a node may produce |

Exceeding one fails the node that was about to execute with kind `budget`.
The run ends `failed` and its outputs are invalid: a run stopped by a budget
is an invalid inspection, never a rejected part. `budget` and `cancelled`
are not recoverable (`NodeErrorKind::is_recoverable`); later error-handling
constructs will not be able to catch them.

`ov run --max-operations N --max-duration-ms MS --max-loop-iterations N
--max-collection-size N` sets the limits from the
command line.

### What a run reports

`NodeReport::nested` of a call node holds one `NestedRun` (subgraph, optional
iteration, status, duration, the node reports inside, recursively). The
duration of the call node includes everything that ran inside it.

`ov run` prints nested runs indented under the call; `ov run --json` contains
them. `ov run <file> --subgraph ID` runs one subgraph on its own, with its
inputs as `--input` (`Workflow::standalone`).

## Editing

Edit commands ([editing-session.md](editing-session.md)):

| `op` | Fields |
| --- | --- |
| `set_subgraph` | `id`, `name`, `description`, optional `category` (kept when absent; parts trimmed, empty ones dropped) — creates an empty subgraph or renames one |
| `duplicate_subgraph` | `from`, `to`, optional `name` — copies interface, variables and nodes (node ids kept) under a new id; refused (`duplicate-subgraph`) when `to` exists. Nothing runs the copy yet |
| `remove_subgraph` | `id` — refused (`subgraph_in_use`) while a node calls it |
| `insert_node` | optional `id`, `node` (a node as in the file: `{"call": "scale", …}` or `{"type": …}`), optional `position` |
| `set_order` | `node`, `after` |
| `within` | `subgraph`, `command` — applies a graph command to the graph of a subgraph |

Every command that edits a graph (`add_node`, `insert_node`, `remove_nodes`,
`set_binding`, `connect`, `disconnect`, `set_type_argument`, `set_order`, the
input, output and variable commands) works inside a subgraph through
`within`. One undo step per command, as before.

`Session::check_expression_in` and `Session::connection_candidates_in` take
the subgraph the port is in. Diagnostics inside a subgraph have
`location.subgraph` set.

The layout sidecar (format version 2) stores positions and a viewport per
subgraph under `subgraphs`; `{"op": "within", "subgraph": …, "update": …}`
moves nodes, sets the viewport or collapses a node there.

## Subgraphs as reusable functions

`DocumentState::functions` (`ov_session::function_index`, derived on every
state, never stored) describes every subgraph as a function:

- `used_by`: every node that runs it, at any depth, as `scope` (the graph
  the node is in, `null` for the workflow's own), `node` and `role`
  (`body`, `then`, `case 0`, …);
- `calls`: the subgraphs its own nodes run; `depends_on`: every subgraph it
  runs at any depth; `recursive`: it runs itself (a compile error);
- `node_types`: the registered node types its nodes are instances of;
  `nodes`: how many nodes it has.

MCP offers the same index as the `functions` view of `inspect_workflow`.

## In the desktop editor

- The node library lists the subgraphs of the open workflow. From there a
  subgraph is opened, called (button or drag onto the canvas), duplicated,
  removed or created. Functions are listed by category (uncategorised
  last); the search filters by id, name, description and category. Inside
  a subgraph, the workflow panel edits its name, description and category.
  Each entry shows how many nodes use it; expanded, it lists the uses
  (clicking one opens the graph the node is in and selects it, following
  the first use of each enclosing subgraph), the subgraphs it runs and the
  node types it uses.
- **New from template** (toolbar) copies a workflow file chosen as the
  template to a new file and opens that (`Session::new_from_template`,
  MCP `new_from_template`): the template is read, never written; a file
  that exists is never replaced (`file_exists`); identifiers are the
  template's, and relative paths resolve against the new file. Any
  workflow can serve as a template; there is no template registry.
- A node that calls a subgraph is drawn from the derived definition by the
  generic node renderer and has a button that opens the subgraph. The
  inspector offers the same.
- A breadcrumb bar above the canvas shows where the canvas is and leads
  back. The workflow panel, the variables, the inspector, expression
  completion and connection feedback all follow the graph that is shown,
  and edits made there are sent as `within` commands.
- A problem inside a subgraph names it in the problems list; clicking it
  opens the subgraph and selects the node.

The frontend keeps no model of subgraphs: which graph is shown is view
state, everything else is read from `DocumentState`.

## Not implemented

- Run results on the canvas of a subgraph (status, values, timings of nested
  nodes). The run report contains them; the editor shows them for the
  workflow's own graph only.
- Inlining a call (the inverse of `extract_subgraph`,
  [transactions.md](transactions.md#extracting-a-subgraph)).
- Editing `after` in the desktop editor (the command exists).
- Generic subgraphs, subgraphs shared between workflow files, and passing a
  subgraph as a value.
- Renaming a subgraph id.
