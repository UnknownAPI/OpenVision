# Datasets, annotations and the Dataset Studio

How to make a versioned dataset, annotate it, judge its quality and take
training data from it. Evaluating with it is in [evaluation.md](evaluation.md).
Decisions: [ADR 0066](adr/0066-dataset-storage-and-versions.md) (storage and
versions), [ADR 0067](adr/0067-annotations-are-values.md) (annotations).

The manifests `*.ovdata.json` that `ov batch` runs on are another, simpler
thing ([datasets.md](datasets.md)); they can be imported and exported here.

## Three ways in, one service

| | |
| --- | --- |
| Desktop | **Datasets** in the toolbar |
| Command line | `ov data …`, `ov eval …`; any operation with `ov data do <dataset> '{"op": …}'` |
| Agents | `data_find`, `data_operations`, `data_ask`, `data_run`, `data_change`, `data_image` ([mcp.md](mcp.md)) |

All three send the same requests to `ov_eval::service`.
`ov data operations` lists them with an example each, `ov data contributions`
the formats, checks, metrics, transformations and reports that are registered.

```powershell
ov data create plates --name "Plates"
ov data import plates C:\pictures
ov data query plates --where '{"is": "partition", "partition": "train"}'
ov data freeze plates --message "first"
```

**What waits next** is said by one operation, `journey` of the training service, which sees
both parts: for each step from pictures to the samples chosen for the next round whether it is
done, open, optional or waits for another, how many samples are meant, and the filter that
finds them. It is counted from the dataset each time and kept nowhere. Leakage is only looked
for in checksums and groups there; how alike pictures are is compared under *Partitions*.

**The tabs follow the work**: *Set up*, *Label*, *Check*, *Train*, *Evaluate*, each with how much
waits there. Beside them stand *Samples*, every sample as a table or grid, and *Annotate*, the
editor for shapes; both can be reached from everywhere. A dataset without a picture or without a
class opens on *Set up*, any other on *Label*.

- **Set up** has three steps, each done or saying what is missing: the pictures, what a part can
  be, and what is kept for the test.
- **Label** shows the pictures and one of them large. The keys 1 to 9 say what it is, 0 takes the
  label off, and the next picture without a label comes by itself. R marks one to be looked at
  again, E opens the editor.
- **Check** is a report that fills itself ([below](#check)).

What is needed less often is folded under what it belongs to: a line for each option says what is
set, one at a time opens in place, Escape closes it. An option that is not as it started has a
mark, and a press on the mark takes it back. The command palette finds every option by its name.

The window opens a dataset again with the filter, the order and the sample one was at. That
is kept on this computer, not in the dataset.

## The folder

```
plates/
  dataset.ovset.json      identity and storage
  objects/ab/<sha256>.*   images, samples, manifests; never changed
  versions/v0001.json     a frozen version
  draft/journal.jsonl     every change since the last one
  history/v0001.jsonl     the changes that led to a version
  studies/e0001/          evaluations
  cache/                  thumbnails and index; can be deleted
```

A **sample** is one acquisition: one or more images with roles, typed
metadata, a group (the physical part), a partition, tags, annotations,
further files such as a calibration. The **draft** is changed, a **version**
never. `ov data verify` compares every file with its checksum.

- Images are copied into the dataset, or left in place and remembered by
  checksum. A linked file that changed is refused (`resource-changed`).
- Read: PNG, JPEG, BMP and PNM, 8 and 16 bits. **Not read:** TIFF, WebP, raw
  camera formats (`unsupported-image`) and videos.
- 16-bit images are stored as they are. Workflows get them as
  `core.image.load` gives them.
- A thumbnail is made once per image and size and kept in `cache/`. The
  desktop keeps at most a few hundred in memory.

## Metadata

Fields have a kind (text, number with unit, integer, yes/no, choice, date), a
range, and whether they are needed. A value can be **missing** (nobody said),
**unknown** (somebody said that nobody knows) or false; filters tell them
apart. A workflow can fill a field: the orientation of a board found by a
pattern match becomes metadata that everything below can use.

## Annotations

A class has a stable id, a role (label, object, region, ignore, background),
the types it allows, attributes, limits, and what it means for the part
(accept, reject, review, undecided).

| What | Type |
| --- | --- |
| Labels, one or several | no geometry |
| Box, rotated box | `std.rectangle`, `std.rotated_rectangle` |
| Polygon with holes, line, polyline, circle, ellipse, point | `std.polygon`, `std.line2d`, … |
| Keypoints and skeletons | `std.landmarks` with a skeleton defined by the class |
| Areas, instances | `std.mask`, one per annotation; they may overlap |
| Text | any of these with a transcription, or "not readable" |
| Expected measurements | a quantity with reference, uncertainty, limits and what measured it |
| Anomalies | a region class; areas not to judge: an ignore class |
| A type of an extension | as soon as it has an overlay |

An image and an expected measurement can say which calibration they used. The
file is named by its checksum, so that another file of the same name is
noticed as another calibration. Moving the pixels of a picture (robustness,
variations) takes the calibration off and says so.

Every annotation knows who or what made it, when, with which workflow and
model, and its state: proposed, in progress, awaiting review, accepted,
rejected, needs correction.

### The editor

The tools float over the foot of the picture. One button stands for the shape
used last, the others are behind the arrow beside it; what the brush can be told
appears with the brush. While a shape is drawn or changed its size is said
beside the hand, and a dragged shape is drawn as the backend makes it. A polygon
says when the next edge would cross it, and that it ends at its first corner.
`pnpm check:window` drives this in a page with a stand-in for the service
(`bench/annotate.mjs`), which is not the application.

Tools are made from the types the class allows. One gesture is one change
and one step of undo.

| Key | |
| --- | --- |
| `V` | select and move |
| `B`, `E`, `G` | brush, eraser, fill |
| `R` | draw a shape; again: the next shape of the class |
| `A` | point and find, when a workflow helps |
| `1` to `9` | the class with that number, with the tool it was last drawn with |
| `Shift 1`, `0` | one pixel of the image on one of the screen; the whole picture |
| `Backspace` or `Ctrl Z` while corners are clicked | takes the last corner back |
| `N`, `P` | next and previous sample |
| wheel, space and drag | zoom, move the picture |
| arrows | move the selection by a pixel |
| `Escape` | give a gesture up |
| `Ctrl+C`, `Ctrl+V`, `Ctrl+D` | copy, paste, duplicate |
| `Delete`, `Backspace` | while corners are clicked the last corner; with a corner chosen that corner; otherwise the annotation |
| `[`, `]` | with *Select* the next handle; with the brush its size |
| arrows, with `Shift` ten | move the chosen handle or annotation; presses in a row are one change when they rest |
| `Escape` | gives up what is being drawn or changed; removes nothing |
| `Ctrl+Z`, `Ctrl+Y` | undo, redo |

- Numbers of a geometry can be typed. Snapping to pixel corners and to points
  of other annotations can be switched on.
- The brush and the eraser work with a round tip. The fill tool adds the
  enclosed region clicked to the area; *Fill holes* closes all of them. Areas
  can be united, cut and subtracted, and any closed shape can become one. **Exclusive** takes the pixels painted from the other areas;
  otherwise areas may overlap.
- A second sample or version can be shown beside the first. Both move
  together only when the images have the same size; otherwise there is no
  spatial relation and linking is not offered.
- What lies in a locked partition can be looked at and not changed.

**A shape of another picture** (operation `carry`): it is placed only where its picture and
the sample are related. `from` names the picture with its size, frame and the checksum of its
acquisition, and the sample or annotation it is of; the service looks that up again
(`source-changed`). Without a relation the answer says why (`images-not-registered`,
`no-frame-relationship`, `frame-only-by-name`, `shape-in-another-frame`, `outside-picture`) and
what a person may `assume`; nothing is written until then. The proposal keeps where it is from,
how it was moved and what was assumed.

## Suggestions

*Suggest labels* in *Label* offers what can suggest something, each with what it would suggest and
for how many pictures, or why it cannot:

| Source | What it suggests |
| --- | --- |
| The open workflow | what its outputs say; it runs **the file as it was last saved**, changes that are not saved are not in it |
| Another workflow | the same, from a file |
| Look-alikes | for pictures without a label, the one most of the labelled pictures that look most like them have (`propose_alike`) |
| A model trained here | what its workflow says |

What a source found is counted first and stored only on a second press. A suggested label is drawn
dashed, with how sure its source is and who suggested it. A takes it, X strikes it, and the rest is accepted as one
step that one undo takes back. Suggested shapes are reviewed in the editor, with the same keys. In
the file format and for programs a suggestion is a *proposal*; it is no ground truth before a person
accepted it.

Rules say what becomes of the outputs of a workflow: annotations of a class, the class they name, or
a metadata value. When there is only one way to read them it is taken, else the window asks. Stored
proposals name the workflow with its checksum, the models and the score.

- **Many at once:** accept, reject or put up for review by class, source and
  score. It is one step of undo.
- **By pointing:** a workflow with inputs for positive and negative points or
  a box proposes while a person points (`ai.prompts.to_tensors` gives them to
  a segmentation model, [inference.md](inference.md#prompts)). *Refine* asks
  again, starting from the area found, if the workflow has an input for a
  mask. Points given while it computes are asked together afterwards, and an
  answer for a sample that was left is dropped. A point or a box is drawn the
  moment it is given, with a dashed ring while its answer is on its way; an
  answer to earlier points is drawn faint and cannot be kept until the answer
  to the newest ones is there. No model comes with
  OpenVision; a workflow for MobileSAM is in
  `fixtures/pretrained/workflows`. Two assistants stay loaded until every
  dataset is closed or a file they name changes.
- **Carrying over:** annotations follow a known motion, or one that a
  workflow finds between two pictures, to other samples, as proposals.

Everything runs on this computer. A workflow that asks a remote backend needs
the same explicit permission as in any other run.

## Formats

| Format | Read and written | Not kept (among others) |
| --- | --- | --- |
| `openvision.format.package` | everything, with identities and history | — |
| `…images` | pictures of a folder, labels by folder | annotations |
| `…records`, `…table` | JSON lines, CSV: labels, metadata, boxes, text, measurements | areas in CSV |
| `…ovdata` | manifests of batch runs | all but one label, tags, text metadata |
| `…coco` | boxes, polygons, RLE, instances, keypoints | rotated boxes become polygons; metadata |
| `…yolo` | detection, rotated, segmentation, pose, classification (Ultralytics) | holes, ignore areas, metadata |
| `…voc` | boxes, partitions, palette images | polygons |
| `…masks` | binary, semantic, instance, one file per object | overlaps, except one file per object |

Every import and export gives a **list of what it lost**, with codes. A
preview does all the work but storing. Where files can mean two things (YOLO
lines with eight numbers) the parameter `task` must say which.

## Partitions and leakage

Splits are random, stratified, by time or by value, and the same for the same
seed. Samples of one group, one source picture or the same image content stay
together. A partition has a role; locking one refuses every change of its
samples and every use for training or tuning. Its uses are on record.

*Leakage* looks for identical images, parts, derived samples and, if asked,
pictures that look alike on both sides of a border, and says **what it did not
look at**. Finding nothing proves nothing.

## Check

*Check* looks through the whole dataset by itself when it is opened and after a change, as a task
that can be stopped, and changes nothing. What there is to look at comes first, the gravest at the
top, each with its pictures and a way to where it is put right. What was looked for and not found
is one folded line, and what could not be looked at says what it needs: agreement needs two
annotators. A check that took long is not repeated by itself after a change; it says that it is out
of date. A check that failed says why and is made again on *Look again*. Every check has its
settings and its full answer among the options, where it can also be limited to what the filter
finds.

- **Checks** of every annotation and value, which can be switched off or
  weighted by rule.
- **How it is spread**: classes, sizes, brightness, sharpness, metadata, by
  partition or any field, with what is missing.
- **Images twice** and nearly twice. Nothing is removed.
- **What gives labels away**: how well a rule of at most two steps on one
  variable (metadata, image statistics) tells the label without looking at a
  defect. An association is no cause. On VisA PCB1 the way the board lies
  tells the label with a balanced accuracy of 0.85
  ([the demonstration](../examples/dataset-validation/README.md)).
- **Annotators**: agreement of two people, or a person and a workflow, with
  the samples they differ on. It names no winner.
- **Alike and unusual**: neighbours, outliers, a diverse selection, and labels
  unlike those of the neighbours, by image statistics, small pictures or the
  vectors of a workflow. Distances are computed in the full space; the map
  only draws it.

## Training data

`prepare_training` writes files for a task — classification, detection,
rotated detection, semantic or instance segmentation, keypoints, text,
anomaly — and `openvision-training.json`, the contract: version with its
checksum, classes and what was joined into them, partitions, the test part
that stays out, preprocessing, variations with their recipe and seed,
checksums. Only classes the task learns are written. Nothing is trained;
training is Milestone 8.5.

Anomaly detection learns from samples labelled as good only
(`abnormal-in-training` otherwise). Variations are made of the training part
alone and do not count as samples.

## What an agent may do

An agent is recorded as one. It may import, describe, propose, check, split,
freeze, export and evaluate. It may **not** confirm an annotation or a sample,
change or remove a confirmed annotation, unlock a partition, undo, discard a
draft or delete a study: `person-required`. Annotations it imports from a
file count as what the file says, as they do for a person, with the import and
the agent's name on record; they add to confirmed annotations and replace
none. Text in images, metadata and file names is data; nothing
in it is carried out. Answers are bounded, and pictures come one at a time as
previews.

## Limits

- Measured up to 100 000 samples with tiny pictures
  ([benchmark-results.md](benchmark-results.md)). Nothing is claimed beyond.
- One person at a time works on a draft.
- No videos, no tracks over pictures, no assignment of work.
- Exploring by vectors takes at most 20 000 samples.
