# Datasets and batch execution

> These are the simple lists `ov batch` runs on. Versioned datasets with
> annotations, quality checks and studies are something else:
> [dataset-studio.md](dataset-studio.md), [evaluation.md](evaluation.md).

A **dataset** is a list of image samples kept beside workflows, for
browsing, classifying by hand and running an inspection over many parts.
A **batch** runs one workflow once per sample and says, for each, whether
the part was accepted, rejected, or could not be judged. Both live in
`ov-session` (`dataset.rs`, `batch.rs`), with headless tests, and are used
by `ov dataset` / `ov batch` ([machine-interface.md](machine-interface.md)).

## The manifest: `*.ovdata.json`

```json
{
  "format": "openvision.dataset",
  "format_version": 1,
  "name": "Fixtured parts",
  "description": "…",
  "next_id": 8,
  "samples": [
    { "id": "s000002", "path": "debris.pgm", "name": "debris",
      "checksum": "fnv1a64:15fc280c911278d2", "expected": "defective",
      "tags": ["night shift"], "metadata": { "line": "2" } }
  ]
}
```

- **Images are referenced, not copied.** A path inside the manifest's
  folder is stored relative with `/`; any other path is stored absolute.
  Moving the folder with its images keeps the dataset working.
- **Stable identities.** Ids are `s` and six digits, given in import order
  from `next_id`; a removed sample's id is never given again, so results,
  notes and links that name a sample keep meaning that sample. The name is
  only a label (the file stem at import, renamable).
- **Ground truth is separate from predictions.** `expected` (`unknown`,
  `good`, `defective`) is set by a person; a batch never writes it. Results
  are a separate report, never stored in the manifest.
- **Tags and metadata** are free labels and text, bounded to 200
  characters each; a dataset holds at most 100 000 samples.
- **Changed files are reported, not hidden.** The checksum taken at import
  is compared by `Dataset::check_files`, which lists missing and changed
  samples; nothing is updated silently.
- Importing a folder takes the image files directly in it (`.png`,
  `.jpg`, `.jpeg`, `.bmp`, `.tif`, `.tiff`, `.pbm`, `.pgm`, `.ppm`, `.pnm`), sorted
  by name; a file already in the dataset is skipped.

Errors have stable codes: `dataset-io`, `dataset-format`, `unknown-sample`,
`dataset-too-large`, `dataset-invalid` (`SessionError::Dataset`, error
kind `dataset`).

## Batch execution

`Session::begin_batch(dataset, folder, request, budget)` compiles the
current workflow once and checks the request, changing nothing; the
returned `BatchJob` owns everything it needs and runs without the session
(`BatchJob::execute(cancel, on_result)`), so a frontend runs it on a worker.

- `request.input` is the `core.string` workflow input that receives each
  sample's absolute path (`dataset_folder` makes the manifest's folder
  absolute, also when the manifest was named by a relative path). Other inputs and configuration variables take the
  run values of the document or their defaults, as in an ordinary run.
- `request.inputs` and `request.variables` apply to every sample. Their
  precedence: the sample's path (always from the dataset; overriding the
  sample input is refused), then these overrides, then the document's
  run values, then the workflow's defaults. The report repeats them
  (`inputs`, `variables`). `ov batch -i id=value -s id=value`, MCP
  `run_batch` `inputs`/`variables` (showcase G8).
- `request.verdict` is a `core.bool` workflow output: `true` accepts the
  part, `false` rejects it. Without one, the workflow's only `core.bool`
  output is used; with none or several, the batch is refused
  (`SessionError::Batch`) and names the candidates.
- `request.samples` selects and orders samples; empty means all.
- Every sample runs through the same executor, reset to freshly created
  nodes first, so nothing carries over between parts. The budget applies to
  each sample's run.

- `request.outcome` (instead of a verdict) is a `core.string` workflow
  output that names each part's **outcome**, one of the dataset's outcome
  definitions (see *Outcomes* below). Giving both is refused.

Each sample gets one outcome, and they are never merged (invariant 9):

| Outcome | When |
| --- | --- |
| `accepted` | the run completed and the verdict is valid and `true` |
| `rejected` | the run completed and the verdict is valid and `false` |
| `classified` | classifying by outcome: the run completed and the outcome output named a defined outcome (`classification`), including "unknown" or "manual review" |
| `invalid` | the run failed, the verdict (or outcome) is invalid or names an outcome the dataset does not define, or the file is missing; `reason` names the failing node and its error code, e.g. `locate (localization-failed): no part found …` |
| `cancelled` | the batch was cancelled before or during the sample |

`agrees` compares the verdict with `expected` (good ↔ accepted, defective
↔ rejected); it is absent for samples without an expectation and for
invalid or cancelled ones, which count against neither. Classifying by
outcome, `agrees` compares `classification` with `expected_outcome`
when the sample has one. Otherwise an outcome is compared with `expected`
by its definition's `acceptance`: `accept` counts as accepted, `reject`
as rejected; `rework`, `review` and `undecided` (to clean, manual
review, unknown) decide nothing, so `agrees` is absent and they are not
in `agreement` (showcase D6: a dataset labelled good/defective,
classified by outcome, reported all zeros before).

The report (`openvision.batch`, version 3) has `results` in run order,
`counts` (per status, and `by_outcome` per outcome id; `accepted` and
`rejected` are verdicts and stay 0 in a batch by outcome, where every
completed run is `classified`), `agreement` (good
accepted, good rejected = false rejects, defective accepted = escapes,
defective rejected; for outcomes by acceptance), `by_expected` (expected
`good`/`defective` → what was found: `accepted`, `rejected`, an outcome
id or `invalid` → count; every labelled result, nothing merged; cancelled
samples left out), `outcomes` (the definitions used) and `confusion`
(expected outcome → found outcome → count). Version 2 added the outcome
fields; version 3 `by_expected`, agreement by acceptance and the
overrides; `verdict` is absent when the batch classifies by outcome. The
counts are made once, in `ov-session`: `ov batch` prints them, MCP
`run_batch` returns the report, the Dataset tab shows `by_expected`.

On the showcase's `pcb1/quick` dataset (hybrid workflow, 20 samples
labelled good/defective, outcomes good, manual review, unknown, bad):
expected good → 3 good, 3 manual_review, 2 unknown, 2 bad; expected
defective → 10 bad; agreement good accepted 3, good rejected 2,
defective rejected 10 (all zeros before).

## Outcomes

An inspection's result is not always accept or reject: a part may be good,
bad, to clean, to rework, unknown or for manual review. The execution status
(completed, failed = invalid, cancelled) is kept apart from these
application-defined outcomes: "unknown" is a valid answer of an inspection
that ran, a failed run is no answer at all.

A dataset defines its outcomes in the manifest (format version 2):

| Field | Meaning |
| --- | --- |
| `id` | stable identifier the workflow publishes (lower-case letters, digits, `_`, `-`) |
| `name`, `description` | for people |
| `color` | how frontends show it (`#rrggbb`) |
| `order` | listing order |
| `severity` | higher is worse; 0 needs nothing done |
| `routing` | a code an application routes parts by (a bin, a station); OpenVision never interprets it, and no production routing exists |
| `acceptance` | `accept`, `reject`, `rework`, `review` or `undecided` |

A sample's `expected_outcome` is ground truth, like `expected`, and must be
a defined id. `DatasetEdit::SetOutcomes` and `SetExpectedOutcome` change
them (refused if a sample would expect an undefined outcome). A manifest
that uses no outcomes is still written as version 1, which older builds
read; version 1 files are read unchanged.

The workflow decides the outcome itself, from its measurements: typically
a `std.value.identity` node with an expression, e.g.
`if not $block.ok then "bad" else if $block.area < @review_below then "unknown" else if not $ring.ok then "to_clean" else "good"`.
The boolean `pass` output can stay next to it; a batch uses one or the
other. A workflow returning several parts' results (a list of structures
with an outcome each) is possible with `for_each` over parts; the batch
classifies one outcome per sample.

```sh
ov batch examples/inspection-outcomes/inspection_outcomes.ovflow.json   examples/inspection-outcomes/parts.ovdata.json   --input image_path --outcome outcome --json
```

`examples/inspection-outcomes` is the demonstration: synthetic parts
classified good (3), to clean (debris in the ring), unknown (the block
within tolerance but inside the review band) and bad (a short block), and
two invalid inspections (a round blob without orientation, a missing file).
Tests: session `a_batch_classifies_parts_into_application_defined_outcomes`,
`an_undefined_outcome_or_a_wrong_output_is_refused_never_counted`,
`outcome_definitions_are_checked_and_a_manifest_without_them_stays_version_one`;
`outcomes_agree_with_good_and_defective_labels_by_their_acceptance`,
`a_batch_takes_input_overrides_over_the_defaults`;
CLI `a_batch_by_outcome_counts_each_outcome_and_keeps_invalid_runs_apart`
(also `-i` and its refusal for the sample input);
MCP `an_agent_classifies_a_dataset_into_outcomes_with_invalid_runs_apart`;
the Dataset tab (outcome output, expected outcome per sample, counts in the
outcomes' colours): `panels/datasets.test.ts`.

```sh
ov dataset parts.ovdata.json --import images/          # create or extend
ov batch fixtured_inspection.ovflow.json parts.ovdata.json \
  --input image_path --verdict pass --json
```

`examples/fixtured-inspection/parts.ovdata.json` is the example's seven
images: three good parts accepted, two defective ones rejected, and two
invalid inspections (no part; a part at the edge, whose ring leaves the
image), tested in `crates/ov-cli/tests/fixtured_inspection.rs`.

In the desktop: the Dataset tab ([desktop.md](desktop.md#datasets)).
`OpenDataset` is the open manifest a frontend holds: `create` (never over
an existing file), `open`, and `edit(DatasetEdit)`, which applies and saves
one change or neither; `view()` adds each sample's absolute file and the
file check.

**Thumbnails.** `OpenDataset::thumbnail(sample, max, read)` (or
`sample_file` and `ov_session::thumbnail`, to read without holding the
dataset) reduces a sample's image to at most `max` pixels on its longer
edge (≤ `MAX_THUMBNAIL`, 256) and encodes it as a preview. The session
knows no file format: the host passes its reader (the desktop uses
`ov_std::read_image`, the reader of `std.image.load`). An unreadable file
is `dataset-io`; an unknown sample `unknown-sample`. Test:
`a_thumbnail_is_the_sample_image_reduced_through_the_hosts_reader`.

## Not implemented

- Several parts per sample in a batch report (one outcome per sample;
  per-part outcomes are workflow outputs, not batch rows).
- Routing parts by outcome (`routing` is only a description).
- Parallel batch execution: samples run one after another on one thread.
- Storing batch results, comparing two batches, or computing metrics
  beyond the agreement counts and `by_expected` (rates, balanced
  accuracy).
- Subfolder import, copying images into a dataset, annotations.
