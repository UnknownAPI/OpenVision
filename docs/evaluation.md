# Evaluation studies

How good is an inspection, on what, and how sure is that? A **study** runs a
workflow on a frozen version of a dataset ([dataset-studio.md](dataset-studio.md)),
or takes what another program found, and compares it with the ground truth.
Decisions: [ADR 0068](adr/0068-evaluation-studies.md).

```powershell
ov eval run plates @study.json
ov eval show plates e0001
ov eval results plates e0001 --filter false_acceptance
ov eval report plates e0001 --format html --to report.html
```

The desktop has the same under **Datasets → Evaluate**, agents through
`data_ask` and `data_change`.

## A study

```json
{
  "name": "Boards, hybrid",
  "objective": "Are defective boards told from good ones?",
  "version": "v0001",
  "query": { "condition": { "is": "partition", "partition": "test" } },
  "predictions": {
    "from": "workflow", "path": "pcb_hybrid.ovflow.json",
    "outputs": [
      { "output": "outcome", "becomes": { "as": "annotations", "classes": { "good": "good", "bad": "defective" } } },
      { "output": "mask", "becomes": { "as": "annotations", "class": "defect" } }
    ],
    "read": { "score": { "output": "score" } }
  },
  "options": { "abstentions": ["unknown", "manual_review"] },
  "gates": [{ "metric": "acceptance.false_acceptance", "maximum": 0.05, "basis": "interval" }]
}
```

- The rules are those of proposals: outputs become annotations, which are
  compared with annotations.
- A workflow input can get the image, the source's image, a metadata value or
  a constant. **Nothing gives it the ground truth.**
- Kept in `studies/e0001`: the definition, the workflow as it was, checksums
  of every file it names, settings, computer, every result as it was said,
  the comparison, the metrics. A stopped study goes on where it was, with the
  same things only (`study-changed` otherwise).
- Predictions of another program: a COCO result list, or one JSON line per
  sample: `{"sample": "s000001", "score": 0.8, "predicted": [{"class": "dirt", "geometry": …}]}`.

## Numbers

Every metric has the counts it is made of, an interval, and a reason when it
has no value. **Undefined is not zero**: the precision of a class that was
never reported is undefined. Metrics appear only for what the predictions can
contain. A run that failed counts as wrong.

| Group | What | Checked against |
| --- | --- | --- |
| `labels.*` | accuracy and balanced accuracy of all labelled samples and, as `*_decided`, of those that were decided; precision, recall and F1 by class, micro F1, exact match and Hamming loss of several labels, confusion matrix with *declined* and *not valid* | hand calculation |
| `acceptance.*` | defective accepted and good rejected, of all and, as `*_decided`, of the decided; sent to a person; undecided | hand calculation |
| `score.*` | AUROC, average precision, samples without a score; curves | the published example of scikit-learn, counting of all pairs |
| `objects.*` | recall and precision at an overlap, average precision at an overlap of 50 % and over 50–95 %, false ones per picture, for boxes, rotated boxes, polygons and masks | a second implementation, a published example |
| `areas.*` | IoU, Dice, precision and recall of pixels by class, mean IoU, regions seen, false regions; curves of pixel scores (a map of another size counts where it lies in the image) | hand calculation, a published example |
| `landmarks.*`, `poses.*` | share within a distance, mean error, angle with symmetry | hand calculation |
| `text.*` | exact, characters wrong, before and after a stated normalisation | known distances |
| `measurement.*` | bias, errors, stated uncertainty | hand calculation |
| `execution.*`, `time.*` | invalid runs, time of a run | — |

- `objects.average_precision` names its method. Only the average over classes
  and overlaps is an mAP.
- A region counts as *seen* from a covered share on that is an option
  (default one half).
- **Not every outcome is good or bad.** `unknown` and *manual review* are kept
  apart: a share of undecided parts beside the errors of the decided ones.
- Intervals: Wilson for shares of independent samples, otherwise a bootstrap
  that draws whole parts. Samples of one part are not independent.
- **No false acceptance is not a rate of zero.** With 0 of 50 the 95 % bound
  is about 6 %; the report says so.

From every number the way leads back to its samples, and from a sample to the
picture as the workflow got it, with both annotations.

**Not decided is not left out.** A result like *manual review* or *unknown*
(`abstentions`), a failed run and a missing prediction count as *not right* in
`labels.accuracy`, `labels.balanced_accuracy` and every rate "of all". So the
balanced accuracy is **not** one minus the mean of false acceptance and false
rejection unless everything was decided. The `*_decided` metrics leave the
undecided out; read them only together with `acceptance.undecided`: an
inspection that answers the easy parts looks good there.

## Comparing

`compare_studies` takes the samples both have and tests pairs. Its answers
are *better*, *worse* and *not shown*. Studies with other samples, versions or
rules are compared on what they share, with a warning, or refused.

## Thresholds

`thresholds` shows every operating point with its errors, and with costs the
expected cost. Looking changes nothing. `choose_threshold` writes down which
was chosen, on which samples and why; on a locked partition it is refused
(`partition-locked`). The chosen value is put into the workflow by a person
or a patch, not by the study.

## Gates

A limit on a metric gives `pass`, `fail`, `insufficient_evidence` (too few
independent samples, or an interval across the limit) or `not_applicable`.
`ov eval run` then ends with exit code 1. A gate that passed is no approval
for production.

## Conditions

Levels run the same samples under changed pictures: turned, moved, darker,
blurred, noisy, covered … by built-in and extension transformations with a
seed. Annotations follow the picture; what is cut off or covered is left out
and counted. A workflow that takes an image gets the changed one; a workflow
that takes a path gets a temporary PNG file of it. Every condition has numbers
of its own. They say what a change of
the picture does to the workflow, not how a real camera or lamp behaves.

## Measurement systems

`measurements` analyses the readings of a study, `ov eval measure --csv` a
table from any instrument. Columns: `part`, `measured`, and where known
`operator`, `camera`, `station`, `trial`, `time`, `uncertainty`, `reference`,
`reference_uncertainty`, `decision`; every other column is a condition.

- **Errors**: bias with its interval, spread, RMS, largest, and how many lie
  within the stated uncertainty.
- **Gauge study**: variance of repeats, operators (or cameras, stations),
  their interaction and parts; share of the study variation and of the
  tolerance. Crossed, nested or a single operator, as **said** — a design that
  does not fit is refused. Negative estimates are set to zero and marked.
- **Linearity**, **drift over time**, dependence on conditions.
- **Decisions**: passed and failed against what the reference says, with
  *indeterminate* and *invalid* apart.

The same data that lets the spread between parts be computed says nothing
about repeatability without repeats, and observed spread does not replace a
stated uncertainty. Expected results come from published text book examples
(Minitab's crossed and nested data, the NIST handbook) and from simulations.
**No compliance with AIAG or ISO procedures is claimed.**

Real parts measured with an independent instrument are still missing. The
tables to fill in are in
[`physical-studies`](../examples/dataset-validation/physical-studies), the
plan in [physical-validation-protocol.md](physical-validation-protocol.md).

## A sample, in the workflow again

`sample_inputs` says what to run a workflow with to see a sample in it: for a sample of a
study its workflow, the values and variables the study gave, and the file of the picture. It
says too what would **not** be as the study had it: a file that was changed since, a constant
the study set, a picture it changed for a condition, an input that takes a picture and not its
name. What the sample is known to be is not among the values, unless the study itself gave it.
Nothing is run. In the window: *Run in the workflow* and *Debug* beside a result, or the result
taken there by hand ([carrying things](ux/design-system.md#carrying-things)).

```sh
ov data do plates '{"op":"sample_inputs","sample":"s000006","study":"e0001"}'
```

## Reports

HTML, Markdown, CSV, JSON and those of extensions: what was asked, data and
partitions, files with checksums, numbers with intervals, plots, gates, worst
samples, and what limits the result. The HTML page is made for printing;
print it for a PDF.

## Limits

- The memory a workflow takes is not measured.
- The bootstrap takes fewer resamples when a study is large, and says how many.
- Many metrics or thresholds looked at give many chances to be lucky; nothing
  corrects for that.
- Looking at the results of every sample reads the whole study: 0.3 s at
  100 000 samples.
