# Training backends and workers

How something that trains models is added to OpenVision. Using them:
[training.md](training.md). Why it is so:
[ADR 0070](adr/0070-training-backends-and-workers.md).

There are two ways to the same contract, `ov_core::training::TrainingBackend`:

- **in an extension** (Rust, in the process): implement the trait and call
  `Registrar::register_training_backend`. `example.training` in
  `examples/extensions/ov-ext-example/src/training_backend.rs` does it with
  `ov-core` alone: a small linear classifier that really learns, without
  Python;
- **as a worker** (any language, a process of its own): a folder with
  `openvision-worker.json`. `training/torch` is one.

Either way OpenVision chooses and prepares the data, keeps the experiment,
proves the exported model and evaluates it. A backend describes itself,
learns, and writes a model.

## What a backend says about itself

Nothing in OpenVision knows an architecture by its name. An `Architecture`
has an id in the namespace of its extension, its tasks, parameters (kind,
default, limits, unit, description, common or advanced), metrics with their
direction, ways to begin with their licence and normalisation, picture
sizes, precisions, exports, presets, what the data has to have, and its
limitations. Command line, agents and the Studio's form are made from it.

`learns: false` says that something is computed once: no epochs, no loss.

## Prepared data

A job names a folder with `data.json` (`openvision.prepared-data`,
`PreparedSet`):

- pictures as PNG files of exactly the size the model sees (lines of text
  may differ in width), made by the code of `ai.preprocess`;
- `normalization`: what turns 0–255 into the numbers of the model;
- classes with their numbers; per sample `labels`, `objects` with `box`,
  `rotated`, `polygon`, `points`, `mask`, or a `mask` of the whole picture
  (0 nothing, 1 the first class, 255 does not count), `text`, `normal`,
  `weight`;
- `parts.training` and `parts.validation`. There is no other part: locked
  samples are not in the folder, and the job does not say that they exist.

Coordinates are pixels with the centre of the first pixel at 0.5; angles are
radians from x towards y.

## The manifest of a worker

```json
{
  "format": "openvision.training-worker", "format_version": 1, "protocol": 1,
  "id": "acme.trainer", "name": "Acme", "version": "1.0.0",
  "description": "…", "licence": "…", "remote": false, "resumes": true,
  "limitations": ["…"],
  "command": { "windows": ["trainer.exe"], "unix": ["./trainer"] },
  "environment": ["CUDA_VISIBLE_DEVICES"],
  "architectures": "architectures.json",
  "setup": [ { "id": "cpu", "title": "…", "command": ["…"], "needs": "…",
               "sources": ["https://…"], "download_mb": 1, "disk_mb": 1 } ]
}
```

`architectures` is a file, so that everything can be shown before anything
is installed. OpenVision finds workers in the folder `training` beside the
program or above it and in those named by `OV_TRAINING_WORKERS` (folders or
manifests, separated as in `PATH`), **never** in the current folder, a
dataset or a workflow: opening a file must not bring a program with it.

## The protocol

Version 1. One JSON object per line, UTF-8, at most 1 MiB: requests on the
standard input, answers on the standard output, nothing else on either.
Standard error is kept for messages (the last 40 lines). Pictures, weights
and tensors are files named with their SHA-256, never in a line. OpenVision
starts one process per job with a clean environment: what a program needs to
start, and the variables the manifest names.

| Request | Answer in `result` |
| --- | --- |
| `{"type":"hello","id":0,"protocol":1}` | `{"protocol":1, …}`; another version is refused with `unsupported-protocol` |
| `{"type":"environment","id":1}` | versions, devices with their precisions |
| `{"type":"describe","id":1}` | the architectures |
| `{"type":"check","id":1,"job":…}` | facts and warnings; trains nothing |
| `{"type":"train","id":1,"job":…}` | the outcome: best and last checkpoint, why it ended |
| `{"type":"export","id":1,"job":…}` | the model, its inputs and outputs, further tensors, the decoder, what the network itself says to some pictures |
| `{"type":"cancel"}` | `{"type":"cancelled"}` as the answer to what runs |

Every other request ends with `{"type":"done","id":…,"result":…}` or
`{"type":"failed","id":…,"error":{"code":"…","message":"…"}}`. In between
come events; an unknown one is logged, not an error:

| Event | |
| --- | --- |
| `effective` | parameters, device, precision and versions it really runs with, before the first step |
| `progress` | `stage`, `epoch` of `epochs`, `done` of `of` |
| `metrics` | `part` (`training`, `validation`), `epoch`, `values` |
| `checkpoint`, `checkpoint_removed` | file, size, SHA-256, values, whether it is the best |
| `resources` | memory now and at most, of the device too |
| `log` | `level`, `text` |

Rules a worker keeps:

- **Never another device or precision** than the job names:
  `device-unavailable`, `unsupported-precision`.
- A loss that is not finite ends the training: `loss-not-finite`.
- A checkpoint belongs to data, classes, picture, architecture and
  parameters; another one is `incompatible-checkpoint`.
- It answers `cancel` soon: after 30 seconds it is ended, with its children.
- **When its standard input closes, it ends.** So no worker outlives an
  OpenVision that crashed.
- It writes only below `job.out`. It does not use the network.

`crates/ov-train/tests/worker.rs` holds a worker that behaves badly in every
way these rules name; `training/torch/tests/test_worker.py` speaks the
protocol with the real one.

## Proving a model

`export` gives tensors beside the model: what the trained network itself
answered to some prepared pictures, and how far another computation may be
from it. OpenVision runs the file in its own runtime, compares, and runs
the generated workflow on the original pictures. A model that differs stays
`exported`, with the difference, and cannot be released. An extension whose
format only its own inference backend reads
([inference](inference.md)) goes the same way.

## Trust

A worker is **not a sandbox**: it can do what the user can. Install only
those you trust. What the contract prevents are accidents: a worker that
prints, hangs, crashes, floods or outlives its caller. Calls into an
extension are contained: a panic is an error of the backend (`training-backend-panicked`,
[ADR 0017](adr/0017-panic-containment.md)).

## Choosing samples

`Registrar::register_sample_selector` adds a way to rate which samples are
worth a review (`ov_core::selection::SampleSelector`): it gets what a model
said of each candidate, a second model if there is one, vectors and numbers,
and gives each one a number and a reason. `example.selector.wanted_class`
(`src/wanted_class.rs`) is one.
