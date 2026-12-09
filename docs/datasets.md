# Datasets and batch execution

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
- `request.verdict` is a `core.bool` workflow output: `true` accepts the
  part, `false` rejects it. Without one, the workflow's only `core.bool`
  output is used; with none or several, the batch is refused
  (`SessionError::Batch`) and names the candidates.
- `request.samples` selects and orders samples; empty means all.
- Every sample runs through the same executor, reset to freshly created
  nodes first, so nothing carries over between parts. The budget applies to
  each sample's run.

Each sample gets one outcome, and they are never merged (invariant 9):

| Outcome | When |
| --- | --- |
| `accepted` | the run completed and the verdict is valid and `true` |
| `rejected` | the run completed and the verdict is valid and `false` |
| `invalid` | the run failed, the verdict is invalid, or the file is missing; `reason` names the failing node and its error code, e.g. `locate (localization-failed): no part found …` |
| `cancelled` | the batch was cancelled before or during the sample |

`agrees` compares the verdict with `expected` (good ↔ accepted, defective
↔ rejected); it is absent for samples without an expectation and for
invalid or cancelled ones, which count against neither. The report
(`openvision.batch`, version 1) has `results` in run order, `counts` per
outcome, and `agreement` (good accepted, good rejected = false rejects,
defective accepted = escapes, defective rejected).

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

- Parallel batch execution: samples run one after another on one thread.
- Storing batch results, comparing two batches, or computing metrics
  beyond the four agreement counts.
- Subfolder import, copying images into a dataset, annotations.
