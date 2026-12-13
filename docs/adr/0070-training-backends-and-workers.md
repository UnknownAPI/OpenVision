# ADR 0070 — Training backends and workers

Status: accepted (2026-12-13)

## Context

Milestone 8.5 lets people train their own models. Training needs a framework
(in practice Python and PyTorch, about a gigabyte on a computer without a
GPU), and what it needs changes from year to year. OpenVision must stay usable
without any of it; the engine must not know a framework or a family of models;
and extensions must be able to bring their own way of training.

A model is only useful if inference does to a picture exactly what training
did, and it can only be trusted if somebody can say later which data it saw.

## Alternatives

- **Train in Rust** (`burn`, `candle`, `tch`): no Python, but `tch` links
  libtorch into the process, and the others would still need an ONNX export of
  every layer used. Kept possible: a backend can be native.
- **Python inside the process** (PyO3): a crash, a leak or a
  blocked interpreter takes the desktop down, and every OpenVision build would
  depend on one Python version.
- **Call an existing framework's command line** (Ultralytics, Anomalib,
  MMDetection): fast to begin with. Ultralytics is AGPL-3.0, which an
  Apache-2.0 product for industry cannot require. Anomalib is Apache-2.0 and
  good, but brings some hundred packages, fetches weights from the network by
  itself, and its preprocessing would have to be rebuilt by hand for
  inference. Each has its own data format, progress and errors. They can be
  added as workers of their own.
- **A training service over HTTP**: needed for another computer, too much for
  the own one: a port, authentication, a life cycle.

## Decision

**A contract, not a framework** (`ov_core::training`). A `TrainingBackend`
says what it is, what it runs with now (`environment`), which architectures it
has, checks a job, trains and exports. Architectures describe themselves:
tasks, parameters with kinds, limits and defaults, metrics, ways to begin,
picture sizes, precisions, exports, licence and limitations. Frontends draw
editors from that; none of them names an architecture. Extensions register
backends through `Registrar::register_training_backend`. Calls are contained
like every other call into an extension.

**Prepared data.** OpenVision, not the backend, chooses samples, refuses
locked partitions, maps classes and writes the data: pictures exactly as
`ai.preprocess` gives them to a model, annotations in the pixels of those
pictures, variations already made. A backend normalises, batches and learns.
So training and inference share one implementation of resizing, a backend
needs no annotation code, and two backends can be given the same data.

**A worker is a process.** A manifest (`openvision-worker.json`) names the
command, the protocol versions and the environment variables it may see.
OpenVision starts one process per job and talks to it in lines of JSON:

- one request per line on its standard input: `hello`, `describe`,
  `environment`, `check`, `train`, `export`, `cancel`;
- answers and events on its standard output, which belongs to the protocol
  alone: the worker moves its own file descriptor 1 to the log before anything
  is imported, so a library that prints cannot break it;
- everything else it says goes to its standard error and into a bounded log.

`hello` gives protocol versions; no common one is an error that names both.
Lines, logs and events are bounded. Pictures, weights, checkpoints and
tensors are files, named with their SHA-256. An error has a code, a sentence
and what to do. Cancelling is asked for first; after a grace period the
process and its children are ended. A worker whose standard input closes ends
itself, so that no worker outlives a crashed OpenVision.

**The first worker** is `training/torch`: PyTorch, locked with `uv`, set up in
the project folder by an explicit command that says before what it fetches and
how much room it takes. Its architectures are written here under Apache-2.0.
It never opens a network connection; weights to begin with are ONNX files the
user already has, named by path and checksum, and are read as data.
Checkpoints are written so that they can be read without executing anything
(`torch.load(weights_only=True)`).

**Strictness.** A device is never replaced by another, a precision neither; a
number that is not finite ends the training; a checkpoint of other data, other
parameters or another architecture is not resumed from.

## Consequences

- Nothing changes for an installation that does not train.
- A worker can be written in any language, and run elsewhere if something
  carries the protocol and the files (ADR 0071).
- **A worker is not a sandbox.** It runs with the rights of the user. It gets
  a clean environment and a working folder of its own, which prevents
  accidents, not attacks. Only workers one trusts may be registered; a
  dataset never names one.
- Pictures are prepared once per picture size, which costs disk space.
- The worker's metrics are its own. What a model is worth is said by studies
  (ADR 0068) of the exported model in a real workflow.

## Open questions

- Streaming augmentation (new variations in every epoch) happens in the worker
  only for simple changes; variations with registered transformations are made
  before.
- Several GPUs and several computers for one training are not designed.
