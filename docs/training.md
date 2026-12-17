# Training models

OpenVision trains, adjusts, proves and releases models on its own datasets.
Nothing of this is needed to inspect: what comes out is an ordinary ONNX
model resource with an ordinary workflow, and an installation without
Python runs it. Decisions: [ADR 0070](adr/0070-training-backends-and-workers.md)
(backends and workers), [ADR 0071](adr/0071-experiments-and-models.md)
(experiments and models), [ADR 0072](adr/0072-choosing-what-to-annotate.md)
(choosing samples).

Every operation exists once, in `ov_train::service`. The command line
(`ov train`), MCP ([agents need a permission of its own](agent-permissions.md))
and the *Train* tab of the Dataset Studio pass requests to it.
`ov train operations` lists all of them with an example; `ov train do`
carries out any of them.

## From pictures to a released model

```sh
ov train setup openvision.torch                 # what would be fetched, from where; exit 1
ov train setup openvision.torch --yes           # fetches it into training/torch
ov data freeze plates -m "first"                # a training names a frozen version
ov train tasks plates                           # what can be learned, or why not
ov train outline plates classification > first.json
ov train check plates @first.json
ov train run plates @first.json                 # t0001
ov train export plates t0001                    # m0001: an ONNX file, proven
ov train evaluate plates m0001 --where '{"is":"partition","partition":"test"}'
ov train approve plates m0001 --note "line 3"
```

## The environment

Training needs a *backend*. `openvision.torch` is a program of its own
([training-worker.md](training-worker.md)) whose packages are pinned by a
lock file and installed with [uv](https://docs.astral.sh/uv/) into
`training/torch/.venv`. Nothing is installed unasked: `setup` says the
command, the addresses, the size and waits for `--yes`. With NVIDIA
hardware there is a second way, `--with cuda`. What is installed under
which terms: [LICENCES.md](../training/torch/LICENCES.md).

`ov train environment openvision.torch` says versions and devices. A device
is never replaced by another one: a job for `cuda:0` on a computer without
one fails with `device-unavailable`.

| | processor | NVIDIA (CUDA) | Apple (MPS) |
| --- | --- | --- | --- |
| Windows x86-64 | verified | lock file made, never run | – |
| Linux x86-64 | CI | lock file made, never run | – |
| macOS arm64 | lock file made, never run | – | reported when found, never run |

## What can be learned

| Architecture `openvision.torch.…` | Task | Begins with |
| --- | --- | --- |
| `classifier` | `classification`, `multi_label` | nothing, SqueezeNet 1.0, ResNet-50 |
| `detector` | `detection` | nothing, ResNet-50 |
| `rotated_detector` | `rotated_detection`, `pose` | nothing, ResNet-50 |
| `segmenter` | `semantic_segmentation` | nothing, ResNet-50 |
| `instances` | `instance_segmentation` | nothing, ResNet-50 |
| `points` | `keypoints` (one object per picture) | nothing, ResNet-50 |
| `patchcore` | `anomaly`, a memory of patches | SqueezeNet 1.0, ResNet-50 |
| `padim` | `anomaly`, a distribution per place | SqueezeNet 1.0, ResNet-50 |
| `stfpm` | `anomaly`, student and teacher | SqueezeNet 1.0, ResNet-50 |
| `autoencoder` | `anomaly`, reconstruction | nothing |
| `reader` | `text`, one line | nothing, PP-OCRv5 |
| `embedding` | `embedding` | nothing, SqueezeNet 1.0, ResNet-50 |

`ov train architecture openvision.torch detector` says everything one can be
told: every parameter with its limits and what it does, picture sizes,
presets, exports, limitations. The Studio draws its form from the same
description, also for the architectures of an extension.

Weights to begin with are files you have (`initialization.file`);
`fixtures/pretrained/fetch.mjs` gets the ones named here and says where from
and under which licence. Nothing is downloaded by a training. ImageNet
weights are free to use, but the pictures they were learned from are not all
licensed for every purpose; the model cards say what is known.

`patchcore` and `padim` compute something once. They have no epochs and no
loss, and none is shown. Both are implementations of the published methods:
PatchCore with a greedy coreset and the re-weighted distance (Roth et al.
2022), PaDiM with a Gaussian with full covariance per place and the
Mahalanobis distance (Defard et al. 2021).

## What it learns from

A definition names a frozen version and queries for the training and the
validation samples. Before anything is read:

- **Locked partitions are refused** (`partition-locked`). The partitions
  named in `data.test` are written into the contract and nothing of them is
  read. The worker gets no path to them. What counts is the lock of today,
  also when the version is older: a sample that has moved into a locked
  partition since, or a copy of its picture, is refused in every version, for
  training, export and variants alike.
- **Proposals are not labels.** Only ground truth counts: what a person drew
  or accepted, and what was imported as such. `data.trust.reviewed_only` is
  stricter. `data.trust.weak` lets unreviewed proposals in deliberately,
  above a score and with a weight; the contract and the model say how many,
  and they never validate. The weight scales what a picture adds to the loss.
  PatchCore and PaDiM have no loss and weigh nothing; their log says so.
- Samples nobody has looked at are left out or refused
  (`data.unmarked`); they are never taken for good ones without being told.
  To validate an anomaly model, a sample whose only fault is of a class left
  out (`data.classes`) is left out, too.
- Pictures in both parts, or nearly the same ones, are warned about.
- An anomaly model learns from good samples only (`abnormal-in-training`).

OpenVision prepares the data itself: the pictures exactly as `ai.preprocess`
gives them to the model in an inspection, annotations in the pixels of those
pictures. `data.augmentation` adds variations made with the registered
transformations ([evaluation.md](evaluation.md#conditions)); annotations are
moved with the picture, and what cannot be moved refuses the variation.
Prepared data is named by what it depends on and used again by the next
experiment.

## Experiments

`experiments/t0001` of the dataset holds everything:

| File | |
| --- | --- |
| `experiment.json` | the definition, complete: every value, also the usual ones |
| `contract.json` | version and checksum of the dataset, classes, parts, what was left out and why |
| `samples.json` | which samples were used |
| `state.json` | what changes: progress, numbers, checkpoints, failure, environment |
| `events.jsonl`, `log.txt` | at most 64 MiB and 4 MiB |
| `checkpoints/` | the best, the last and as many others as `budget.checkpoints` |

Trainings of one dataset wait for one another. `cancel` stops one within
seconds and keeps its checkpoints; there is **no pause**. Instead
`resume` goes on from a checkpoint in a new experiment, with the optimizer,
the schedule and the random numbers of the old one, and only if data,
classes, picture, architecture and parameters are the same
(`incompatible-checkpoint`). If the program ends while it trains, so does
the worker, and the experiment says `interrupted`. A failed or interrupted
one is never called completed, whatever checkpoints it has.

`duplicate` copies a definition and writes down what was changed, `sweep`
makes one experiment per combination (at most 64), `compare` puts
definitions, curves and models side by side, `configuration` writes a file
another computer can repeat. The same seed on the same computer and device
gives the same numbers; other computers may differ in the last digits.

`budget` limits time, memory, threads, checkpoints and disk.

## Checkpoints and models

A checkpoint is not a model. `export` makes one:

1. The worker writes an ONNX file and compares it with the network.
2. OpenVision writes the model resource: preprocessing from the contract,
   classes, decoder, further tensors (a memory of patches, means,
   covariances), all with checksums; and a workflow beside it.
3. **OpenVision runs the file itself** and compares it with what the network
   had said, for the tensors and once more from the original picture files.

| Stage | Means |
| --- | --- |
| `exported` | a file exists; it could not be run here or differs (`export-differs`) |
| `compatible` | it says here what the network said |
| `evaluated` | there is a study of samples it was not made with |
| `approved` | a person released it; the version before is `retired` |

A number from the training moves none of these. `evaluate` is an ordinary
[study](evaluation.md) and says how many of its samples the model was trained
or chosen with. Approving changes no workflow: a workflow names a model by
its file and checksum, and whoever is responsible for it changes that.
`ov train approved` is what a deployment reads. Going back is approving the
earlier version again.

`variant` makes an `fp16` or `int8` model as a version of its own with its
own proof and studies. Ranges of `int8` come from **training** pictures only.
Its weights have 7 bits: with 8, x86 processors without VNNI cut sums off, and
the same file found nothing on one computer that was right on another (seen in
CI). A study of an `int8` model holds for the kind of processor it ran on:
repeat it on the computer of the inspection.
Its numbers are expected to differ; they are written down, and a study says
what that costs. PatchCore and PaDiM have no variants: their distances lose
their meaning.

**Trust.** Checkpoints are read with PyTorch's `weights_only`, networks from
ONNX as data; neither runs code. A model file is still input for a native
runtime: take models only from people you trust.

## What to annotate next

`select` chooses samples worth a review from those nobody has annotated:

```sh
ov train select plates 20 --model m0001 --selector openvision.margin
ov train queue plates s0001
```

A *selector* rates: `confidence`, `margin`, `entropy` (classes),
`doubtful_objects` (scores near the limit), `boundary` (numbers near their
limit), `lowest`, `highest`, `disagreement` (two models), `novelty` (far from
what is annotated). Without one the choice is random. `spread` keeps the
chosen ones apart: `farthest` (greedy k-centre) or `groups` (k-means, the best
of each). `hard` takes what a study got wrong. Nearly equal pictures are
chosen once, unless `repeats` is set. An extension can bring selectors.

Samples of locked and of test partitions are never chosen: whoever annotates
a sample because a model finds it hard has begun to develop with it.

`s0001` keeps the request, the model with checksums, who could have been
chosen, and for each one the reason. `propose` writes what the model said as
*proposals*; a person accepts, corrects or rejects them in the editor, and
what a person accepted is frozen into the next version. Nothing here trains
by itself or releases anything.

Whether this is worth it depends on the data. Measured with 28 + 2 × 20
labels and several starts: [examples/model-training](../examples/model-training/README.md).

From a study, *Choose what to annotate next…* above its results begins a choice with exactly
the kinds of mistakes that are listed. From a chosen sample the arrows go through those that
are still open, and the way back leads to the queue as it is then.

## On another computer

`ov train serve openvision.torch --token-file … --store …` offers a backend
to another OpenVision. It listens on the own computer only; the other one
comes through a tunnel (`ssh -L`), which brings encryption and proves who is
there. The other end names it in `OV_TRAINING_REMOTES` (a JSON file only its
owner writes).

Nothing is sent because a job was started. `ov train transfer plates t0001`
says what would be sent, how much and where to; `--allow` gives leave for
this data and this backend, by checksum, and for the model file the training
begins with, if there is one. Programs cannot give it (`person-required`).
From a training, only files in `checkpoints/` are taken back. What is verified is the protocol between two programs
on one computer, not a network, and no service that costs money.

## Cleaning up

`ov train do plates '{"op":"clean"}'` names prepared pictures no experiment
needs and what interrupted exports left, none while an experiment is worked on; with `"delete": true` a person
deletes them. Experiments, checkpoints, models and selections are deleted by
people only, and a number is never given again.
