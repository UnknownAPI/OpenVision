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
  "format_version": 1,
  "name": "Dark Area Ratio",
  "description": "…",
  "inputs":  { "<input id>":  { "type": "core.float", "description": "…", "default": 0.8 } },
  "outputs": { "<output id>": { "type": "core.bool", "description": "…", "unit": "px",
                                "source": { "node": "<node id>", "port": "<port id>" } } },
  "nodes":   { "<node id>":   { "type": "std.math.divide", "type_version": 1,
                                "inputs": { "<port id>": { "const": 1 } } } }
}
```

Input bindings: `{"const": <literal>}`, `{"connection": {"node", "port"}}`,
`{"input": "<input id>"}`. Unknown fields are rejected. Files with another
`format_version` are refused with a specific error; migrations will be applied
in `Workflow::from_json`.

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
  "format_version": 1,
  "viewport": { "x": 40.0, "y": 120.0, "zoom": 0.5 },
  "nodes": { "<node id>": { "x": 280, "y": 0, "collapsed": true } },
  "run_inputs": { "<input id>": "sample.ppm" }
}
```

- `nodes`: canvas position in whole units; `collapsed` is omitted when false.
- `run_inputs`: literals the editor supplies for workflow inputs when
  running. Omitted when empty.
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
proposed) is **open**.
