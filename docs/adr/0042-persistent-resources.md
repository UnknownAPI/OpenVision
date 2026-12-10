# ADR 0042: Persistent resources are values with a registered file format

Status: accepted (M6-F)

## Context

A pattern model is trained in a workflow (ADR 0041) and should be saved
once and matched many times: also after the application is closed, in
another workflow, from the CLI, from an agent and from the desktop. Until
now only `ov pattern save` wrote model files, with code specific to
pattern models in the CLI. The desktop could not save a model at all.

The same need will come back for calibrations, reference images, feature
models, ONNX models, anomaly models and resources of third-party
extensions. The central application must not learn about each of them
(invariant 2), and frontends keep no per-type code (invariant 3).

Several kinds of "resource" exist and must stay apart:

| Kind | What it is | Where it lives |
| --- | --- | --- |
| Ephemeral execution resource | what an effect acts on, provided by the host for a run | `Resources` (`RunOptions::resources`) |
| Retained inspection resource | values and images of the last run kept for inspection | the session (image store, run view) |
| Persistent project resource | a value saved as files beside a workflow, referenced by path | this ADR |
| Portable exported resource | the same files, copied elsewhere | this ADR (the files are self-contained and verified) |
| Derived runtime cache | anything recomputed from the above at run time (pyramids, native objects) | never written |

## Alternatives

1. **One command per type** (`ov pattern save`, later `ov calibration save`,
   …) and as many desktop actions. Every new type touches every host.
2. **Serialize values generically** (all fields, images as files). Values
   have no stable serialized form; images never pass through JSON
   (invariant 6), and types differ in what must be checked when read
   (a pattern's checksum, a calibration's validity).
3. **A resource format registered with the type** by the extension that
   owns it: identity, version, file suffix, size bound, the node that
   loads such a file, and a codec that turns a value into named files and
   back. The host does all file work.

## Decision

Option 3.

- `ov_core::persistence`: `ResourceFormatDefinition` (registered with
  `Registrar::register_resource_format`), `ResourceCodec` (`encode`,
  `version_of`, `decode`, `summarize`), `ResourceFile`, `ResourceSummary`,
  `ResourceError` (stable codes) and `read_resource`. A type's format is
  described in the catalog (`TypeDefinition::resource`). SDK 0.5.0.
- A codec never touches the file system. `encode` returns the main file
  and companion files as bytes; `decode` reads companions through a
  function that accepts plain file names only, beside the main file.
- `ov_engine::export_resource` / `import_resource` / `inspect_resource`
  do the file work for every host:
  - the destination is explicit, its folder must exist, and the main file
    ends with the format's suffix;
  - existing files are refused unless the caller asks to replace them;
  - files are written under temporary names and renamed into place,
    companions first and the main file last;
  - all files of one resource are bounded together, when written and
    when read;
  - a file newer than the format's version is refused before decoding;
  - after writing, the files are read back and the checksum compared:
    an export is reported only when the files read back as the value.
- The session keeps the values of the last run whose type has a format
  (`OutputView::resource` names it) and saves them on request
  (`Session::export_output`). They are released with the run's other
  results: `resource-unavailable` afterwards.
- A saved file is referenced, not embedded: `Session::reference_resource`
  checks the file and returns the edit commands that add the format's
  loader node reading that path (relative to the workflow's folder). The
  frontend sends them as one change. The workflow stays semantic and
  small; no binary data enters it.
- Hosts:
  - CLI: `ov resource export|inspect|formats`; `ov pattern save` is
    `export` with a type check.
  - MCP: `export_resource`, `inspect_resource`, `reference_resource`,
    confined to the roots.
  - Desktop: "Save as file" on an output in the inspector, asking before
    replacing; "Use a saved file" in the toolbar.
- `std.pattern_model` (`openvision.pattern`, `*.ovpattern.json`,
  loader `std.pattern.load`) and, in the example extension,
  `example.tolerance` (`*.ovtolerance.json`, loader
  `example.tolerance.load`) use it.

## Consequences

- A new persistent type needs a codec and a loader node in its extension,
  and nothing in the hosts.
- The file work is in one place: the safety rules (overwrite, atomic
  replacement, bounds, names, verification) are tested once
  (`crates/ov-engine/tests/engine.rs`).
- Files written by `ov pattern save` before this change read unchanged:
  the bytes are the same.
- Replacement is atomic per file, not per resource: a crash between two
  renames can leave new companions beside an old main file. The old main
  file's checksum then no longer matches and the resource is refused when
  read (`checksum-mismatch`), never used silently.
- A failed verification leaves the written files in place and reports
  `verification-failed`.

## Open questions

- A project-level resource registry (names, versions, provenance) is
  M6.5; the package manager is M11. Neither is begun here.
- Host-provided resources (`Resources`) loaded from these files, for
  models the workflow should not name by path.
- Format migrations: `version_of` lets a codec read older versions, but
  no format has a second version yet.
