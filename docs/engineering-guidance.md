# Engineering guidance

How to approach a vision engineering task in OpenVision, for people and for
AI agents alike. The `guidance` tool serves each section by its topic (the
`##` headings' ids in brackets). It is general guidance: it names no dataset,
no benchmark, and no answer to any particular inspection.

## Plan before calling [plan]

1. State the goal as a measurable result: what decision the inspection makes,
   on which images, with which acceptable error rates or tolerances, and who
   sets them.
2. Find out what exists before designing: `capabilities` (tools, permissions,
   optional components, backends, what only a person decides), the dataset's
   `overview`, and its README or label files with `read_text`.
3. Read the schema of an operation before its first use (`describe` with kind
   `edit_command`, `*_operations` with `op`). A refused request says where it is
   wrong: change that place, not the whole request.
4. Work in small verified steps: build, run on a few samples, look at the
   results, then widen. Keep a call budget (`begin_task`) and stop to rethink
   when calls stop making progress.

## Data and partitions [data]

- Keep three partitions: training (to learn or tune), validation (to choose
  methods, settings and thresholds) and test (to report once, at the end).
- Lock the test partition before experimenting, and never choose anything on
  it. A search, a training run or a threshold chosen on test data makes the
  test result meaningless.
- Check the data first: classes and their counts, image sizes and formats,
  duplicates, leakage between partitions (the same part in two partitions),
  and whether labels are image-level, regions or masks.
- Annotations a program makes are proposals until a person accepts them.
  Imported labels count as truth; say where they came from.

## Choosing a method [methods]

Choose by what the data offers, and try the simplest method that could work
first, so that a learned model has a baseline to beat.

| Situation | Start with |
| --- | --- |
| Fixed parts, controlled light, defects that differ clearly in brightness or shape | Classical: threshold, segmentation into blobs, measuring them, comparison with a golden part |
| Many normal images, few or no defective ones with labels | Unsupervised anomaly detection trained on normal images only; defect labels serve to validate it |
| Defect masks for a good number of samples | Supervised segmentation; measure the segmented area or regions |
| Image-level labels only, enough of each class | Classification |
| Countable objects with boxes | Detection |
| Dimensions and tolerances | Calibrated measurement (edges, calipers, fitting) |

- With few labelled defects, a supervised model learns little and its
  validation numbers are noisy: an anomaly method trained on normal images is
  usually the stronger first attempt.
- Compare methods on the same validation samples with a study, not by their
  training metrics.

## Training [training]

- A training metric promotes no model. Export the model, let OpenVision verify
  the exported file with its own runtime, then evaluate it with a study on
  validation data.
- Pretrained weights are never downloaded. A random initialization works for
  small models and small images; a larger architecture without pretrained
  weights may need more data than there is.
- Watch the curves: a validation loss that rises while the training loss
  falls is overfitting; stop earlier, augment, or use a smaller model.

## Decisions and thresholds [decisions]

- A model gives scores, masks or boxes; an inspection gives a decision. Build
  the decision from a sample-level measure (a defect area, an anomaly score, a
  count) and a threshold.
- Never invent a threshold or tolerance. Choose it on validation data (a study
  of the measure, then `choose_threshold`) or take it from the part's
  specification, and record where it comes from.
- A decision an agent builds is proposed: a person approves what runs in
  production.
- Keep a rejected part (the inspection ran and said no) apart from an invalid
  inspection (it could not run): they need different reactions.

## Evaluation [evaluation]

- Report the errors that matter for the decision: missed defects (false
  accepts) and false rejects, with their rates and counts, on samples the
  method never chose anything on.
- A metric that cannot be computed is undefined, with its reason, never 0.
- Look at the failures, not only the numbers: retrieve the images of missed and
  false findings and examine them. Say which images you examined; an image
  counts as examined only when its pixels were retrieved.

## Debugging a workflow [debugging]

- Run on one sample and read the intermediate outputs (`get_output`, images
  with `get_image`) from the input towards the failure.
- Compare a passing and a failing sample at the same node.
- Change one thing at a time and run again; keep what was tried and what it
  changed.

## Reporting [reporting]

- Say what was done, with the identifiers of what proves it: the workflow file,
  the experiment and model, the study, the version of the dataset.
- Separate what was measured from what is estimated or proposed, and
  validation results from test results.
- Say what was not done and why: a missing component, a refused permission, a
  budget that ran out.
