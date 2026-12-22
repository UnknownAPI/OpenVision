# The command line for programs

What `ov` offers a program — a script, a CI job, an agent — that works on
workflow files without the graphical application: what it can ask, what it
can change, and how the answers are shaped.

The commands use the same registry, compiler, session and executor as the
desktop application; there is no separate implementation behind them.
Tests: `crates/ov-cli/tests/cli.rs`
(`a_workflow_and_the_catalog_are_described_for_programs`,
`a_patch_is_applied_to_a_workflow_file_or_refused_without_writing`),
`crates/ov-engine/tests/projection.rs`.

A program that wants to hold a workflow open, edit it in steps, run it and
look at its images, without writing files in between, can use the MCP server
instead ([mcp.md](mcp.md)). It uses the same session, patches, inspection
and compact projection; its results follow the same rules (`schema` and
`schema_version`, stable error codes). The demonstration checks that `ov run`
and the MCP server give the same outputs for the same saved workflow.

## Conventions

- **`--json`**: stdout carries exactly one JSON document, also when the
  command fails. Everything meant for people — the error message, the
  reason a patch was refused — goes to stderr. Without `--json`, stdout is
  text for people and its wording is not an interface. When a plugin
  execution provider is configured, a `--json` command runs as a child
  whose own standard output goes to stderr, so native code cannot add to
  the document (ADR 0060).
- **Schemas**: every document has `schema` and `schema_version`.
  Fields are added without a new version; a field that is removed, renamed
  or changes meaning gets one.
- **Exit codes**:

  | Code | Meaning |
  | --- | --- |
  | 0 | the command was carried out and the answer is yes |
  | 1 | it was carried out and the answer is no: a run did not complete, a test failed, a patch was refused, a batch sample was invalid, cancelled or disagreed with its expected classification |
  | 2 | it could not be carried out: bad arguments, an unreadable or invalid file, a workflow with errors where a valid one is needed |

- **Errors** with exit code 2 and `--json`:

  ```json
  { "schema": "openvision.error", "schema_version": 1,
    "error": { "code": "unreadable-file", "message": "cannot read …" } }
  ```

  Codes: `isolation-failed` (ADR 0060: a command run isolated from a plugin
  execution provider's output ended without its document), `unreadable-file`, `invalid-workflow-file`, `unwritable-file`,
  the dataset codes (`dataset-io`, `dataset-format`, `unknown-sample`,
  `dataset-too-large`, `dataset-invalid`), `batch-refused`, `run-input` (a workflow input or variable the session refuses; the same code as MCP, called `invalid-input` before M6.5),
  the pattern codes (`unknown-output`, `output-invalid`, `type-mismatch`,
  `write-failed`),
  `invalid-workflow`, and `command-failed` for everything not yet told apart (invalid run
  inputs, a workflow that does not compile, …; the message says which).
  Errors in the arguments themselves are reported by the argument parser as
  text, with exit code 2.
- **Diagnostics** have stable codes ([execution-model.md](execution-model.md)).

| Command | `schema` |
| --- | --- |
| `ov nodes --json` | `openvision.catalog` |
| `ov types --json` | `openvision.types` |
| `ov functions --json` | `openvision.functions` |
| `ov inspect <workflow> --json` | `openvision.inspection` |
| `ov validate <workflow> --json` | `openvision.validation` |
| `ov patch <workflow> <patch> --json` | `openvision.patch-result` |
| `ov run <workflow> --json` | `openvision.run` |
| `ov run <workflow> --save <output>=<file.png> --json` | the same; a published image (`not-an-image`, `unknown-output` otherwise) is written as a new file (`resource-exists`) |
| `ov run <workflow> --events --json` | `openvision.trace` ([tracing.md](tracing.md#identity-events)) |
| `ov test <suite> --json` | `openvision.test-report` |
| `ov bench <workflow> [--record <dir>] --json` | `openvision.benchmark`; with `--record` every measured time is kept as `b0001.json`, `b0002.json`, … ([ADR 0076](adr/0076-profiles.md)) |
| `ov bench-compare <before> <after> --json` | `openvision.benchmark-comparison`: what makes two records not comparable, and whether a difference is shown; exit 1 when slower |
| `ov plan <workflow> --json` | `openvision.plan` ([ADR 0073](adr/0073-the-plan-as-data.md)) |
| `ov profile <workflow> [--trace-file <file>] --json` | `openvision.profile` ([ADR 0076](adr/0076-profiles.md)) |
| `ov dataset <file> --json` | `openvision.dataset-summary` |
| `ov batch <workflow> <dataset> [-i ID=VALUE] [-s ID=VALUE] --json` | `openvision.batch` version 3 ([datasets.md](datasets.md#batch-execution)) |
| `ov pattern save <workflow> --output <id> --to <file> [--overwrite] --json` | `openvision.pattern-save` ([pattern-matching.md](pattern-matching.md#model-files)) |
| `ov resource export <workflow> --output <id> --to <file> [--overwrite] --json` | `openvision.resource-export` ([ADR 0042](adr/0042-persistent-resources.md)) |
| `ov resource inspect <file> --json` | `openvision.resource-inspect` |
| `ov resource formats --json` | `openvision.resource-formats` |
| `ov backends --json` | `openvision.backends` ([ADR 0047](adr/0047-inference-backends.md)) |
| `openvision-studio --check <workflow>` (the desktop application, no window) | `openvision.desktop-check`: the run report of one run through the application's own session and libraries ([releasing.md](releasing.md#smoke-tests)) |
| `ov backends --check <model> [--device D] [--backend B] --json` | `openvision.model-check`: `compatible`, backend, device, provider, notes and `model_schema`, or `code` and `message`; exit 0 yes, 1 no, 2 not answerable (ADR 0060) |
| `ov calibration methods --json` | `openvision.calibration-methods` |
| `ov calibration target --to <file> --json` | `openvision.calibration-target` |
| `ov calibration detect <project> <images> --json` | `openvision.calibration-detection`; exit 1 if the target was not found in every image |
| `ov calibration edit <project> <commands> --json` | `openvision.calibration-project` |
| `ov calibration fit <project> --json` | `openvision.calibration-fit`; exit 1 if it misses a given limit or could not be validated (nothing is saved) |
| `ov calibration validate <calibration> <project> --json` | `openvision.calibration-validation`; exit 1 if a limit is missed |
| `ov calibration inspect <file> --json` | `openvision.calibration-inspection`; exit 1 for a withdrawn calibration or an image that cannot belong to it |
| `ov calibration transform <calibration> <X,Y> --json` | `openvision.calibration-transform`; exit 1 if a position has no answer |
| `ov calibration measure <calibration> --tool <tool> <X,Y> --json` | `openvision.calibration-measurement`; with limits exit 1 unless it conforms |
| `ov calibration correct <calibration> <image> --to <file> --json` | `openvision.calibration-image` |
| `ov calibration compare <first> <second> --json` | `openvision.calibration-comparison`; exit 1 if further apart than `--max` |
| `ov calibration status <calibration> <status> --note <why> --json` | `openvision.calibration-status` |
| `ov calibration at-height <calibration> --height "5 mm" --uncertainty "0.05 mm" --to <file> --json` | `openvision.calibration-height` |
| `ov calibration simulate --to <folder> --json` | `openvision.calibration-scenes` |
| `ov calibration workflow <project> --to <file> --json` | `openvision.calibration-workflow` |
| `ov data <command> … --json` | `openvision.data.<operation>`: the answer of one operation of the dataset and evaluation service ([dataset-studio.md](dataset-studio.md)); an answer that is a list or a number is in `answer`. Exit 1: `check` or `leakage` found errors, `verify` a changed file, `propose` samples it failed on |
| `ov eval <command> … --json` | the same service, for studies ([evaluation.md](evaluation.md)); exit 1 for `run` and `show` unless every criterion is met |
| `ov train <command> … --json` | `openvision.training.<operation>`: the service of training, models and review queues ([training.md](training.md)); exit 1 when a training does not end, a model is not proven, an environment cannot work, or `setup` was not told `--yes`. `train run` sends progress to stderr |
| `ov train operations --json` | every operation with an example for `ov train do` |
| `ov optimize <command> … --json` | `openvision.optimization.<operation>`: the service of optimizations ([optimization.md](optimization.md)); exit 1 when no trial meets the requirements (`run`, `analyze`) or the final test does not (`evaluate`). `optimize run` sends progress to stderr |
| `ov optimize operations --json` | every operation with an example for `ov optimize do` |
| `ov record run\|show\|events\|at\|again\|compare … --json` | `openvision.workbench.<operation>`: recorded runs ([recordings.md](recordings.md)). Exit 1: `run` when the inspection is invalid, `again` and `compare` when values differ |
| `ov experiment <command> … --json` | the same service: experiments ([experiments.md](experiments.md)). Exit 1: `run` when the inspection is invalid, `promotion` when nothing can be taken over |
| `ov preview <workflow> … --json` | `openvision.workbench.preview`; exit 1 when the run failed |
| `ov compare <before> <after> --json` | `openvision.workbench.compare-workflows`, or `.compare-resources` for two resource files of one format ([projects.md](projects.md)); exit 1 when they differ in meaning. With `--results`: `.compare-results`, both workflows run with the same values ([experiments.md](experiments.md#what-differs)); exit 1 when an output of the workflow differs |
| `ov project find\|usage … --json` | files of a project and who uses them; exit 1 for `--problems` when there are some |
| `ov reuse <workflow> --json`, `ov dependencies <workflow> <node> --json` | `openvision.workbench.reuse`, `.dependencies` ([performance.md](performance.md)) |
| `ov tasks list\|show\|cancel <folder> … --json` | work that takes long, of every program ([tasks.md](tasks.md)) |
| `ov learn <words> --json` | what explains something; with `node:<type>`, `code:<code>` or an id: one entry; with `--copy DIR`: the files of an example. Exit 1: nothing found |
| `ov git status\|log\|show\|branches\|compare\|take\|stage\|unstage\|propose\|commit\|conflict\|resolve <folder> … --json` | version control of a folder, files compared by what they mean ([version-control.md](version-control.md)) |
| `ov workbench operations --json` | every operation of the nine rows above with an example for `ov workbench do` |
| `ov data operations --json` | `openvision.data.operations`: every operation with an example for `ov data do` |
| `ov tool <id> [--args JSON\|@file]` | `openvision.tool-result` (always JSON; an extension's agent tool, as MCP calls it; `unknown-tool`, `tool-failed`, `invalid-arguments` exit 2) |

All at version 1.

## Discovering what exists

- `ov nodes --json`: extensions, types, node definitions with ports,
  defaults and capabilities, functions, the expression language, the
  structured operations.
- `ov types --json`: the types alone (`types`).
- `ov functions --json`: `functions` (with `signature`) and
  `expression_language` (operators, forms, limits).

## Calibrating: `ov calibration`

The [calibration studio](calibration.md) without a screen. A project is an
observation file; every command reads it, does one thing and writes it back.

```sh
ov calibration target --to board.ovtarget.json -s id=board -s columns=9 -s rows=7 -s "spacing=8 mm" --draw board.svg
ov calibration detect bench.ovobservations.json plane.png --check plane_check.png --target board.ovtarget.json
ov calibration fit bench.ovobservations.json --to bench.ovcalib.json --max-rms 0.3
ov calibration measure bench.ovcalib.json --tool distance 250,200 400,210 --sigma 0.1 --lower 23 --upper 24 --json
```

Errors have the studio's codes ([execution-model.md](execution-model.md#error-codes-outside-a-run)).

## Looking into a tensor: `ov tensor`

`ov tensor FILE [--index 0,1] [--offset N] [--limit N] [--json]` reads a
`.npy` or `*.ovtensor.json` file and prints a bounded window (ADR 0056):
the summary, the leading axes fixed at `--index`, statistics of the rest
and at most `--limit` elements (default 16, at most 4096) from
`--offset`. Schema `openvision.tensor-window`. Exit 2 with
`file-unreadable`, `not-a-tensor`, `invalid-index` or a tensor file
error. MCP has the same window for outputs of the last run:
`inspect_tensor`.

## Describing a workflow: `ov inspect`

```sh
ov inspect <workflow> --json [--max-nodes N]
ov inspect <workflow> --compact
ov inspect <workflow>            # a summary and the compact text, for people
```

The JSON description (`ov_engine::inspect`):

| Field | |
| --- | --- |
| `format_version`, `name`, `description` | of the workflow |
| `content_hash` | see below |
| `valid`, `diagnostics` | as `ov validate` |
| `order` | the execution order of the workflow's own graph, `null` if invalid |
| `counts` | `nodes`, `subgraphs`, `bindings`, `expressions`, over the whole workflow |
| `sizes` | bytes of `canonical` (the file), `canonical_minified`, `compact` |
| `inputs`, `outputs`, `variables` | as declared |
| `nodes` | per node: `kind` (the node type, or `core.<operation>`), `operation` (for a structured operation, its part of the file), `inputs` (per port: resolved `type`, `binding` if bound), `outputs` (per port: resolved type), `after`, `bodies`, `capabilities` |
| `nodes_omitted` | nodes left out by `--max-nodes` |
| `subgraphs` | per subgraph: `name`, `description` and the same graph fields |

Types are the ones the compiler resolved for this workflow: a generic port
shows its concrete type, a structured operation the ports derived from its
subgraphs. A node of an unregistered type is listed with its kind and
nothing else.

**Size limit.** `--max-nodes N` lists at most N nodes per graph, in the
order of their identifiers, and reports the rest as `nodes_omitted`.
Counts, sizes and diagnostics always cover the whole workflow. Run reports
are bounded separately ([control-flow.md](control-flow.md#loops)).

### Content hash

`fnv1a64:` and 16 hexadecimal digits over the canonical JSON of the
workflow (`ov_engine::content_hash`). Two files that differ only in
formatting have the same hash; any difference in content gives another.
`ov inspect`, `ov validate --json` and `ov patch` report it.

It answers one question: *is this still the workflow I read?* It is not a
cryptographic hash and says nothing about who wrote a file.

### The compact projection

```
workflow "Guarded log"
in value: core.float = 3.0
state steps: core.int = 0
begin = example.journal.append(entry="begin")
count_begin = set steps(value={steps + 1})
count_end = set steps(value={steps + 1}) after count_begin, guard
end = example.journal.append(entry="end") after guard
guard = try {"body":"root","fallback":"zero"}(value=@value) after begin
out recovered: core.bool = $guard.recovered
out result: core.float = $guard.result
out steps: core.int = $count_end.value
subgraph root
  in value: core.float
  positive = std.control.require(condition={@value >= 0.0}, message="no root of a negative value", value=@value)
  root = std.math.abs(value={sqrt($positive.value)})
  out result: core.float = $root.result
subgraph zero
  …
```

One line per input (`in`), variable (`const`, `config`, `let`, `state`),
node and output (`out`), then the same per subgraph. A node is
`id = type(port=binding, …)`, with ` after a, b` where an order is stated;
a structured operation is written with its key in the file and its
configuration (`call scale`, `set steps`, `try {…}`). A binding is written
as in an expression — `$node.port`, `@input`, a variable by name — a
constant as JSON, an expression between braces. Explicit type arguments
follow the type in angle brackets.

It is a **projection for reading**, by a person or in the context of a
language model. It is derived from the workflow (`ov_engine::compact`),
nothing parses it, and changes are made with patches
([transactions.md](transactions.md)) against the canonical file.

**Left out**: descriptions, display names and units of the workflow, its
inputs, outputs, variables and subgraphs; the version of the node type an
instance was written against; and, as in the file, everything about
layout. Unbound ports are not listed — what their defaults are is in the
catalog. Everything that decides what the workflow computes is there.

**Measured** on the examples of this repository (bytes of UTF-8, from
`ov inspect --json`, field `sizes`):

| Workflow | Nodes | File | Minified | Compact | Compact / file | Compact / minified |
| --- | --- | --- | --- | --- | --- | --- |
| `foreground-ratio` | 7 | 3050 | 1843 | 626 | 21 % | 34 % |
| `dimensional-inspection` | 9 | 5094 | 3433 | 1673 | 33 % | 49 % |
| `width-tolerances` | 5 | 3851 | 2107 | 961 | 25 % | 46 % |
| `guarded-log` | 9 | 3528 | 1906 | 890 | 25 % | 47 % |

Bytes, not tokens: no tokenizer is part of the project. The ratio is worst
where the content is in long expressions and string constants, which the
projection keeps verbatim.

## Changing a workflow: `ov patch`

```sh
ov patch <workflow> <patch> --dry-run [--json]
ov patch <workflow> <patch> [--expect-hash HASH] [--output FILE] [--json]
```

Opens the workflow in an editing session, applies the patch
([transactions.md](transactions.md#patches)) as one transaction and writes
the workflow back. The answer is the `PatchOutcome` of the session plus
`file` (what was or would be written) and `written`.

- **`--dry-run`** evaluates the patch and writes nothing: whether it would
  be accepted, the identifiers its references resolve to, what changes and
  what is affected, the diagnostics and the content hash of the result.
  Nothing is executed.
- **Stale input.** A file has no revision; the guard is the content hash.
  `--expect-hash` (or `expected_content_hash` in the patch) refuses the
  patch with `stale-content` unless the workflow is the one that was read.
  `expected_revision` in a patch refers to a session and is 0 for a file
  that was just opened.
- **Safe write.** Before writing, the file is read again; if its bytes
  differ from what was opened, nothing is written (`file-changed`). The
  result is written to a new file next to the target, which then replaces
  it, so a crash leaves the old file or the new one, never part of one.
  A patch that changes nothing writes nothing.
- **A refused patch** is exit code 1 with
  `{"applied": false, "written": false, "error": {code, message, operation, reason, diagnostics}}`
  and the reason on stderr. The file is untouched.
- **Layout is not written.** The sidecar with node positions is left as it
  is; the desktop application places nodes it has no position for when it
  opens the file. After an `extract_subgraph` from the command line the
  nodes inside the new subgraph are therefore laid out afresh.

Example: `examples/guarded-log/publish_doubled.ovpatch.json`.

```sh
ov inspect examples/guarded-log/guarded_log.ovflow.json --json   # → content_hash
ov patch workflow.ovflow.json publish_doubled.ovpatch.json --dry-run --json
ov patch workflow.ovflow.json publish_doubled.ovpatch.json --expect-hash fnv1a64:… --json
ov run workflow.ovflow.json --json
```

## Not implemented

- **No live coordination with an open document.** `ov patch` works on the
  file. A desktop document open on the same file notices the change when
  its window gets the focus or when it saves, and never overwrites it
  without the person's decision
  ([transactions.md](transactions.md#files-changed-by-other-programs)).
  The check between reading and writing is not a lock: a change made
  between a check and the rename is lost. Live shared sessions belong to
  the agent-accessibility milestone.
- JSON Schema documents for these outputs; the Rust types are the
  definition.
- Queries for one element, or for what a node depends on; `ov inspect`
  describes the whole workflow.
- A parser for the compact projection.
- An author or audit record for patches.
