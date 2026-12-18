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

Begin from what works. `find_learning` with the words of the task finds worked
examples (whole inspections that run, with their images) and the methods behind the
nodes (when they suit, their parameters, common mistakes); `read_learning` reads one,
and `copy_example` puts an example's files into the project. Open it, run it on one
image, then change one thing at a time: a running workflow you adapt reaches a
result sooner than one composed node by node from definitions.

- With few labelled defects, a supervised model learns little and its
  validation numbers are noisy: an anomaly method trained on normal images is
  usually the stronger first attempt.
- Compare methods on the same validation samples with a study, not by their
  training metrics.

## Building an inspection in one transaction [building]

Build with one `edit_workflow` call that holds every operation, after
`new_workflow`: an operation's `ref` names what it adds, and later
operations use it as `{"$ref": name}`; an `id` makes the node's name stable for
expressions (`$area.count`) and later changes. With `policy: "executable"` the
transaction is kept only if the workflow can run. Then `save_workflow`, run
it on a few samples (`data_run`, `op: run_samples`), and evaluate it with a
study. Read a node's ports with `describe` (`ids` for several at once) only
for nodes you have not used yet.

A measure of dark or bright defect area, taking the image as datasets and
studies give it (change `std.image.threshold`'s `threshold` and `mode`, or
put a blur, a golden comparison or blob filtering in between):

```json
[
  {"op": "set_workflow_input", "id": "image", "input": {"type": "core.image", "description": "The part."}},
  {"op": "add_node", "ref": "gray", "id": "gray", "node_type": "std.image.to_grayscale"},
  {"op": "set_binding", "node": {"$ref": "gray"}, "port": "image", "binding": {"input": "image"}},
  {"op": "add_node", "ref": "defects", "id": "defects", "node_type": "std.image.threshold"},
  {"op": "connect", "from_node": {"$ref": "gray"}, "from_port": "image", "to_node": {"$ref": "defects"}, "to_port": "image"},
  {"op": "set_binding", "node": {"$ref": "defects"}, "port": "threshold", "binding": {"const": 200}},
  {"op": "add_node", "ref": "area", "id": "area", "node_type": "std.image.count_nonzero"},
  {"op": "connect", "from_node": {"$ref": "defects"}, "from_port": "image", "to_node": {"$ref": "area"}, "to_port": "image"},
  {"op": "set_workflow_output", "id": "defect_area", "output": {"type": "core.int", "description": "Pixels beyond the threshold.", "source": {"node": {"$ref": "area"}, "port": "count"}}},
  {"op": "set_workflow_output", "id": "defect_mask", "output": {"type": "core.image", "description": "Where they are.", "source": {"node": {"$ref": "defects"}, "port": "image"}}}
]
```

A decision is added only with a threshold chosen on development or
validation data (a study of the measure and `op: thresholds`) or taken from
a specification, and its source written into the input's description. The
inspection stays a proposal: a person approves a production decision.

```json
[
  {"op": "set_workflow_input", "id": "max_defect_area", "input": {"type": "core.int", "default": 1000, "description": "Largest area that passes. Source: <the study and how it was chosen>. Proposed, not approved."}},
  {"op": "add_node", "ref": "decision", "id": "decision", "node_type": "std.value.identity"},
  {"op": "set_binding", "node": {"$ref": "decision"}, "port": "value", "binding": {"expression": "$area.count <= @max_defect_area"}},
  {"op": "set_workflow_output", "id": "pass", "output": {"type": "core.bool", "description": "Whether the defect area is at most max_defect_area.", "source": {"node": {"$ref": "decision"}, "port": "result"}}}
]
```

(The `1000` above is a placeholder for the value you choose, not a
recommendation.) For a trained model, `create_starter_workflow` with a
`decision` makes the same kind of inspection in one call.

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
