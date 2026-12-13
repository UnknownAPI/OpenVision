# ADR 0068 — Evaluation studies

Status: accepted (M8-I to M8-N).

## Context

`ov batch` counts accepted and rejected parts. That is no evaluation: it does
not say with which files, how sure a number is, what was left out, or whether
the threshold was chosen on the same pictures. The showcase found that a
board's orientation gave its label away in VisA; a good score alone would
have hidden it.

## Alternatives

1. **More numbers in the batch report.** No versions, no ground truth but one
   label, and nothing kept.
2. **An external tool** (notebooks, an experiment tracker). Every number
   leaves the traceable part, and an agent cannot use it through the same
   interface.
3. **A service beside the dataset service** (chosen): `ov-eval`, with the
   numbers themselves in `ov-metrics`, pure functions without images or
   files.

## Decision

**A study is kept**: definition, frozen version, checksums of the workflow
and of every file it names, settings, computer, every result, the comparison
and the metrics. An interrupted study continues only with the same things. A
complete one never changes.

**The result is written before the ground truth is read.** There is no
source of workflow inputs that gives annotations. The service does not know
how to give a workflow the answer.

**A metric says what it is out of, how sure it is, and why it is missing.**
Values are `{value}` or `{undefined: reason}`. Nothing undefined becomes 0.
Metrics exist only for what the predictions can contain: a workflow that only
classifies has no recall of objects. Failed runs count as wrong, not as
absent. So do answers that decide nothing, such as *manual review*; the
`*_decided` metrics (added 2026-12-13) leave them out and say so in their
title.

**Resampling is by part, not by picture.** Samples of one group are drawn
together. Intervals are Wilson intervals or the bootstrap; the bootstrap
shrinks with the work and says with how many resamples.

**Two studies are compared in pairs**, on the samples both have, with the
same rules. "Not shown" is a result. A difference is never called shown
because one point estimate is larger.

**A threshold may be looked at freely; choosing one is an entry** with a
reason, refused on a locked partition.

**Gates** are `pass`, `fail`, `insufficient_evidence` or `not_applicable`. With
`basis: interval` an interval across the limit decides nothing. Passing
approves nothing for production.

**Conditions** (robustness) are recipes of transformations with a seed.
Pictures are changed when they are needed; annotations follow through the
mapping. Each condition has numbers of its own, and a changed picture is
never one more sample.

**Measurement systems** are analysed from a study or a table: errors against
references with their uncertainty, variance components (crossed, nested,
single), linearity, drift, and decisions. The layout is said, not guessed. A
design that does not fit is refused. The results are those of the published
text book examples. No standard is claimed.

**One table of operations.** `service::Request` holds everything that can be
asked of datasets and studies. The command line, MCP and the desktop read the
same table, so that each can do what the others can.

**A report is one document** given to writers: HTML, Markdown, CSV, JSON and
those of extensions. A PDF is the printed HTML report, which has rules for
paper; there is no PDF library.

## Consequences

- Average precision is computed as COCO does (101 points) or as VOC did; the
  method is in the result. Agreement with a second implementation is tested.
- A study of a frozen version can be run again anywhere the files are. Times
  are measured and differ.
- The memory a workflow needs is not measured. Times are.
- Several metrics looked at mean several chances to be lucky. Nothing
  corrects for that; a gate written down before is the remedy.

## Open questions

- Optimising parameters (Milestone 9) and training (8.5) use the studies.
- Comparing more than two studies with a correction.
