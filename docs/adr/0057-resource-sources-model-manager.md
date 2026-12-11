# ADR 0057 — Resources created from source files; the Model Manager

Status: accepted (2026-12-11, M6.5 completion). Specification:
[m6.5-deep-learning-inference.md](../specifications/m6.5-deep-learning-inference.md)
"Model management", "Desktop" and "CLI"/"MCP". Builds on ADR 0042
(persistent resources) and ADR 0049 (model resources).

## Context

Before this change a model resource (`*.ovmodel.json`, ADR 0049) could
only be made by running a workflow: `ai.model.load` → `ai.model.describe`
→ export the output (`ov resource export`, MCP `export_resource`, the
desktop's Save as file). That works for programs, but it is not model
management: a person importing an ONNX file had to build a workflow first,
an agent had to write one, and nothing listed which model files a workflow
uses, whether they are still intact, or let one be replaced by another
version explicitly.

The acceptance review of M6.5 named the Desktop Model Manager a required
capability, with these constraints: reuse the resource import/export
architecture, no storage system of its own, nothing frontend-only, and a
workflow that keeps using the exact version it was built with.

## Alternatives

- **A model store** (a folder or database of models the application owns).
  It would be a second storage system beside resource files, with its own
  identity and synchronisation questions. Rejected: resources are files
  beside workflows, versioned and checksummed already.
- **Model-specific session operations** (`import_model`). The session and
  engine must not know a resource type (invariants 2 and the resource
  rule in CLAUDE.md). Rejected.
- **An agent tool of `ov-ai` that imports.** Agent tools are pure JSON→JSON
  and never touch files (ADR 0041). Rejected.
- **A generic capability of resource formats: create a value from a source
  file of another kind.** One SDK addition that every format can use; the
  host keeps all file work. Chosen.

## Decision

1. **`ResourceSource` (SDK 0.10).** A `ResourceFormatDefinition` may carry
   a source: `with_source(ResourceSourceDescription { suffixes,
   description, options }, Arc<dyn ResourceSource>)`. `options` is a JSON
   Schema of the creation options; frontends build their form from it.
   `ResourceSource::create(&mut SourceRequest)` receives the source file's
   name and bytes, the options, a bounded reader of plain-named files
   beside the source, and the inference backends; it returns a `Value` of
   the format's type. Like a codec it never touches the file system.
2. **The host does the file work.** `ov_engine::create_resource(registry,
   source, options, path, overwrite)` reads the source (no symbolic link
   followed) and every file it names (plain names only, beside it), all
   within the format's `max_bytes`, calls the source inside
   `catch_unwind` (`extension-panicked`), and saves the value exactly as
   `export_resource` does: suffix check, no silent replacement, write to
   temporary files, read back and verify. `preview_resource` gives the
   summary without writing anything.
3. **Summaries with tables.** `ResourceSummary::tables` (`SummaryTable`:
   title, columns, rows, `total_rows`, at most 2048 rows kept) lets a
   format show a model's inputs, outputs, labels and files to any frontend
   without per-format code.
4. **Pinned loader inputs.** `ResourceLoader::pins` (`with_pinned_input`)
   names loader inputs that a reference fixes from the file's summary
   (`checksum` or a details key). `openvision.model` pins `ai.model.open`'s
   `version` and `sha256`, so a referenced model is opened only at the
   version and content it had: a changed file is `checksum-mismatch`, a
   replaced version is a refusal, never a silent swap.
5. **References are checked and replaced through the session.**
   `Session::resource_uses()` lists every loader node of the document
   (subgraphs included) with its file checked now: its description, or
   the error (missing, unreadable, checksum), and each pin's pinned and
   actual value. `Session::replace_resource(subgraph, node, path)` returns
   the commands that make a node read another file of its format (path
   and pins), for the frontend to apply as one undoable change; another
   format is `wrong-resource-format`.
6. **Same operation everywhere.** `ov resource create SOURCE --to PATH
   [--options JSON | --options-file FILE] [--dry-run] [--overwrite]
   [--json]`; MCP `list_resource_formats`, `preview_resource` (read) and
   `create_resource` (write, roots only); Tauri `preview_resource`,
   `create_resource`, `resource_uses`, `replace_resource`; the desktop's
   Resources panel (bottom panel), whose creation form comes from the
   catalog's `resource_formats` and their options schema, with a raw JSON
   mode.
7. **`openvision.model`'s source.** Any file a registered backend reads
   (`.onnx`, `example.program`). Options: `id`, `version` (required),
   `name`, `description`, `task`, `labels` or `labels_file` (a text file
   beside the model, one label per line), the provenance fields (`licence`,
   `source`, `author`, `created`, `training_data`, `evaluation`, `notes`),
   `preprocessing`, `postprocessing` (JSON objects) and `backend`. A
   backend reads the schema; the description code is the one
   `ai.model.describe` uses (`ov_ai::resource::describe_artifact`), so the
   node and the importer cannot disagree.
8. **The example extension uses it.** `example.tolerance` is created from
   a drawing callout in a text file (`12.5 +0.1 -0.05`, `12.5 ± 0.1`),
   with an option `line`; `ov-core` stays its only dependency.

## Consequences

- A person imports a model in the desktop without writing a workflow:
  choose the source file, fill the form (or JSON), preview the schema,
  labels and files, save, use in the workflow. The workflow stores the
  path, version and checksum; closing and reopening it uses exactly that
  model, and the Resources panel says when the file is missing, changed or
  another version.
- **One folder per version.** A model's external data keeps its file name
  (the model refers to it by name), so two versions of a model with
  external data cannot share a folder: the second is refused with
  `resource-exists` instead of overwriting the first's data. The
  convention is `models/<id>/<version>/…`; the documentation says so.
- Resource files stay immutable: editing a model's configuration means
  creating a new version, never changing a file a workflow pinned.
- `ResourceSummary` gained a field and `ResourceLoader` and
  `ResourceFormat` gained optional ones: an extension that builds these
  structs literally must add `tables: Vec::new()` (SDK 0.10, a minor
  version before 1.0).

## Open questions

- Exporting a model resource with its files as one archive for transfer
  between machines (today: copy the version's folder).
- Listing every resource file under a folder (a library view) rather than
  those a document references.
