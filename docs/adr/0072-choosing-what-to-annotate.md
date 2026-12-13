# ADR 0072 — Choosing what to annotate

Status: accepted (2026-12-13)

## Context

Annotating is the dear part of a dataset. A model can say which pictures it
is unsure of; whether annotating those is worth more than annotating any
depends on the data, and the literature reports both. Two things must not
happen on the way: a model teaching itself with its own answers, and test
samples wandering into the training because they are hard.

## Alternatives

1. **A sort order in the sample list.** No record of who could have been
   chosen, with which model, or why.
2. **A loop that chooses, labels with the model, trains and replaces.**
   Uncontrolled self-training. Refused.
3. **A selection that is kept, and people who review** (chosen).

## Decision

**A selection is written down** (`experiments/selections/s0001.json`): the
request, the state of the dataset, the model with the checksums of its files,
how many samples could have been chosen and why the others could not, and for
every chosen one its rating, its place and the reason in words. It never
changes, except for what people decide about its samples.

**Rating and spreading are separate.** A selector gives every candidate a
number and a reason, or says that it cannot; extensions bring selectors. The
service then keeps the chosen ones apart (the farthest, or the best of each
group) and leaves out pictures that look the same as a chosen or an annotated
one. Ties are broken by a seed, so a selection can be repeated.

**Locked and test partitions are never offered**, not even with a query that
names them.

**The model's answers become proposals** (ADR 0067), with the model and its
checksum as their origin. Only a person makes ground truth of them. Whether a
sample is done is read from the dataset, not from the selection: a decision
counts wherever it was made.

**Nothing follows by itself.** Freezing the next version, training, and
releasing are separate operations.

## Consequences

- `random` is a strategy like the others, so that the others can be compared
  with it at equal budgets. `examples/model-training/active.mjs` does.
- Uncertainty needs scores that mean something; with a model that is always
  sure it chooses little better than chance.
- Novelty and groups need vectors: those of pixels are enough for pictures
  that are taken alike, others come from an embedding workflow.

## Open questions

- How many samples at once. It is a number somebody gives.
- Ratings made while a training runs (query by committee of checkpoints).
