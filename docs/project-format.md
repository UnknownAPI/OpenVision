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
will live in a sidecar file (planned: `*.ovflow.layout.json`) so that moving a
node never changes the workflow's content.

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
