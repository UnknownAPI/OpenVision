# Project and file formats

## Implemented

### Workflow — `*.ovflow.json`

UTF-8 JSON ([ADR 0004](adr/0004-workflow-file-format.md)). Written
deterministically: two-space indentation, object keys in a fixed order (maps
sorted by identifier), trailing newline. Saving a loaded workflow always
produces the same bytes for the same content.

```json
{
  "format": "openvision.workflow",
  "format_version": 5,
  "name": "Dark Area Ratio",
  "description": "…",
  "inputs":  { "<input id>":  { "type": "core.float", "description": "…", "default": 0.8 } },
  "outputs": { "<output id>": { "type": "core.bool", "description": "…", "unit": "px",
                                "source": { "node": "<node id>", "port": "<port id>" } } },
  "nodes":   { "<node id>":   { "type": "std.math.divide", "type_version": 1,
                                "type_args": { "<type parameter id>": "core.float" },
                                "inputs": { "<port id>": { "const": 1 } } } },
  "variables": { "<variable id>": { "name": "…", "type": "core.float",
                                    "scope": "constant", "value": 0.5 } },
  "subgraphs": { "<subgraph id>": { "name": "…", "description": "…",
                                    "inputs": {}, "outputs": {}, "variables": {}, "nodes": {} } },
  "requires": { "<extension id>": { "version": "0.3.0", "node_types": ["std.math.divide"] } }
}
```

`requires` (version 5, omitted when empty) records which extension each node
type of the workflow and its subgraphs comes from, and that extension's
version when the file was written. Every writer derives it from the registry
(`ov_engine::requirements`): the session on save, `ov patch` and
`ov migrate --write`. Entries for node types no loaded extension registers
are kept exactly as they were read, so a file passed through an
installation without an extension keeps its record. It is information
only: it never changes a run, and `content_hash` leaves it out. An
installation that lacks a node type reports the node with what is missing
(`extension-missing`, `capability-unavailable` or `unknown-node-type`, with
a structured `missing` part; [ADR 0035](adr/0035-unavailable-extensions-and-capabilities.md)).

A node is either of a registered `type` or one structured operation: a
`call` of a subgraph (`{"call": "<subgraph id>", "inputs": {…}}`), an `if`,
a `match`, a `for_each`, a `repeat`, a `try` or a `set`. It may list nodes it runs `after`. See
[subgraphs.md](subgraphs.md), [control-flow.md](control-flow.md) and
[state-and-effects.md](state-and-effects.md). Variables have one of four
scopes: `constant`, `configuration`, `execution`, `state`.

A `type` is a type expression: a plain identifier (`"core.float"`) or an
applied constructor (`{"type": "core.list", "args": ["core.float"]}`); see
[type-system.md](type-system.md). `type_args` is present only on generic
nodes whose parameters were chosen explicitly. Constants are JSON values
decoded against the port's type: an enum constant is its variant identifier,
a list an array, a structure an object keyed by field id, an absent optional
`null`.

Input bindings: `{"const": <literal>}`, `{"connection": {"node", "port"}}`,
`{"input": "<input id>"}`, `{"variable": "<variable id>"}`,
`{"expression": "<text>"}`. Unknown fields are rejected.

`interface` (omitted when nothing is arranged; also in a subgraph) says in
which order and under which headings the inputs and outputs are shown:

```json
"interface": {
  "inputs": [
    {"members": ["image", "part_width"]},
    {"title": "Limits", "advanced": true, "members": ["tolerance"]}
  ]
}
```

It is presentation only: everything refers to inputs and outputs by
identifier, and a run never reads it. Names it leaves out follow in
alphabetical order; names that are not declared are ignored.

An expression is stored as its text, exactly as written (including line
breaks and comments); see [expressions.md](expressions.md). It names
variables, inputs and nodes by identifier. Expression bindings were added
within format version 2: a file without them is unchanged, and a build that
predates them refuses a file that has one (unknown binding kind) instead of
misreading it.

`variables` (omitted when empty) declares named values with a scope of
`constant`, `configuration` or `execution`; see [variables.md](variables.md).

#### Versions and migration

Decision record: [ADR 0014](adr/0014-workflow-format-migration.md).

| Version | Written by | Changes |
| --- | --- | --- |
| 1 | Milestone 1 | — |
| 2 | Milestone 2 | structured type expressions, composite constants, `type_args`, `variables` and variable bindings |
| 3 | Milestone 3 | subgraphs, structured operations on nodes, `after` |
| 4 | Milestone 5 | a subgraph's `category` |
| 5 | Milestone 6 | `requires`: the extensions the node types come from |
| 6 | Milestone 9.25 | `interface`: order and sections of inputs and outputs, only where they are arranged |

A file is written in the oldest version that holds its content
(`Workflow::written_version`): a workflow whose inputs and outputs are not
arranged stays in version 5, so that builds before it still read it and its
content hash does not change ([ADR 0084](adr/0084-interface-arrangement.md)).

`Workflow::from_json` reads every version from 1 to the current one and
upgrades older documents step by step **in memory**
(`Workflow::from_json_migrating` also reports that it did). Version 1 → 2
changes nothing but the version number: every version 1 document is a valid
version 2 document. Version 2 → 3 (subgraphs, `call`, `after`) likewise only
adds: every version 2 document is a valid version 3 document, and version
3 → 4 (a subgraph's `category`) and 4 → 5 (`requires`, empty after a
migration until the file is written with a registry) too. A file from a
newer version is refused with a specific
error before anything else is parsed.

Nothing is rewritten silently:

- The CLI commands that read a workflow (`validate`, `run`, `test`, `bench`)
  never write it.
- `ov migrate <file>` reports the version; `ov migrate <file> --write`
  rewrites the file in the current format after copying the original to
  `<file>.v<N>.bak`. It refuses to overwrite an existing backup.
- The desktop editor shows "Upgraded from format v1 (not yet saved)". The
  first save writes the current format and keeps the original as the same
  `.v<N>.bak` backup; "Save as" leaves the original untouched.

Nodes and types that are not registered (a missing extension, or a
capability such as OpenCV that this build lacks) are kept in the document
as they are, with their bindings, constants, connections, the outputs they
feed, their layout and their `requires` entry, and reported by validation;
loading and saving never drop or replace them.

The example workflows exactly as Milestone 2 committed them (version 2) are
kept in `crates/ov-engine/tests/data/milestone-2/`; the engine tests load,
migrate and run them. The file exactly as Milestone 1 committed it is kept in
`crates/ov-engine/tests/data/milestone-1/` and used by the migration tests of
the engine, the session, the CLI and the desktop end-to-end scenario.

The file contains semantic data only. Node positions and other editor state
live in a sidecar file so that moving a node never changes the workflow's
content.

### Editor layout — `*.ovflow.layout.json`

`name.ovflow.json` → `name.ovflow.layout.json`, written by the editing
session ([editing-session.md](editing-session.md),
[ADR 0009](adr/0009-layout-sidecar.md)). The CLI never reads it.

```json
{
  "format": "openvision.layout",
  "format_version": 4,
  "viewport": { "x": 40.0, "y": 120.0, "zoom": 0.5 },
  "nodes": { "<node id>": { "x": 280, "y": 0, "collapsed": true } },
  "groups": { "g1": { "label": "Preprocessing", "nodes": ["<node id>", "…"], "color": "#f59e0b" } },
  "comments": { "c1": { "text": "Threshold tuned on batch 7", "x": 40, "y": -120, "width": 220, "color": "#fde68a" } },
  "run_inputs": { "<input id>": "sample.ppm" },
  "run_variables": { "<variable id>": 0.25 },
  "subgraphs": { "<subgraph id>": { "viewport": { "x": 0.0, "y": 0.0, "zoom": 1.0 },
                                    "nodes": { "<node id>": { "x": 0, "y": 0 } } } }
}
```

- `subgraphs`: the canvas of each subgraph. Omitted when empty; entries for
  subgraphs that no longer exist are dropped on save. Version 1 files (no
  `subgraphs`) are read as they are.
- `nodes`: canvas position in whole units; `collapsed` is omitted when false.
- `groups` (here and in each entry of `subgraphs`): labelled frames around
  nodes, drawn by the editor. They are layout only and never change what
  the workflow computes. Members that no longer exist are dropped on save,
  and so is a group left without members. A file is written as version 3
  only when it has a group; without one it stays version 2, readable by
  builds that predate groups. `color` is optional.
- `comments` (here and in each entry of `subgraphs`): notes on the canvas —
  text (at most 4000 characters, never empty), position, optional width
  (80–4000) and colour. Layout only. A file with a note or a coloured group
  is version 4; otherwise the oldest version that holds its content is
  written. Versions 1–4 are read.
- `run_inputs`: literals the editor supplies for workflow inputs when
  running. Omitted when empty.
- `run_variables`: literals the editor supplies for configuration variables
  in place of their defaults. Omitted when empty; entries for variables that
  no longer exist or are no longer configurable are dropped on save.
- Keys are sorted, line endings are LF, the file ends with a newline.
- The file is optional. Missing: positions are generated. Unreadable or of
  another `format_version`: ignored with a warning and replaced on the next
  save. Entries for nodes that are not in the workflow are dropped on save.

### Workflow test suite — `*.ovtest.json`

See [testing.md](testing.md).

### Path resolution

Relative paths used by nodes resolve against the run's base directory: the
workflow's directory for `ov run` / `ov bench` (override with `--base-dir`),
the suite's directory for `ov test`.

## Planned

A project directory with a manifest and lockfile:

```
my-project/
  vision.project.toml     manifest: name, required extensions and versions
  workflows/  subgraphs/  recipes/  calibration/  devices/
  assets/  datasets/  tests/  benchmarks/  deployments/
  vision.lock             resolved extension versions, resource hashes
```

Directories are created when first needed. Large resources (images, models)
will be content-addressed and referenced by hash. Once a manifest exists, the
project root becomes the default base directory. The manifest format (TOML is
proposed) is **open**; it is decided with the projects of
[M9 and M9.25](specifications/m9.25-integrated-engineering-experience.md#design-direction).
