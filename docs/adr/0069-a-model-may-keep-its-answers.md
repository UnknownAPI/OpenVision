# ADR 0069: A model may keep its answers

Accepted, 2026-12-13.

## Context

A promptable segmentation model has a slow half that sees the picture (0.5 s)
and a fast half that sees the prompts. A person points several times at one
picture; encoding it every time makes the assistant useless. The result must
never be one for another picture.

## Decision

- **`ai.infer` has an input *Keep Results*** (0 by default: nothing is kept).
  An answer is given again when the session key (backend and version, model
  checksum, device and options), the checked schema and **every input tensor,
  bit for bit**, are the same. *Reused* says so.
- It is a property of inference, not of segmentation: nothing in the engine or
  in `ai.infer` knows about encoders or pictures.
- Kept: at most 64 answers and 512 MiB per node, least recently used first out.
- **An assistant stays prepared** in `ov_eval::service::Desk`: two at most,
  prepared again when the workflow or a file it names changes in size or time,
  dropped when no dataset is open. Its runs follow one another on one executor.
  A workflow with a stateful node gets a new executor for every run.

## Alternatives

- *A cache keyed by the sample.* It needs rules for what invalidates it
  (picture, role, preprocessing, model …), and a forgotten rule is an annotation
  on the wrong picture. Comparing 10 MB of input takes a millisecond.
- *A hash of the inputs.* Slower than comparing, and no safer.
- *A special interactive-segmentation service.* It would put one family of
  models into the core.

## Consequences

- Changing the workflow so that the prepared picture differs is a new question
  without anyone having to think of it.
- The inputs are kept as well, so an answer costs the memory of both.
- The prepared assistant compares what its files hold before it answers (until
  2026-12-14 only their sizes and times); provenance names the checksum that was
  used.

## Open

Whether a run of a workflow over many samples should say that answers were
reused. It does not change results, only times; a study does not set
*Keep Results* by itself.
