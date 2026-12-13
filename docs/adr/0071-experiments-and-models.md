# ADR 0071 — Experiments and models

Status: accepted (2026-12-13)

## Context

A backend (ADR 0070) gives weights and numbers. What an inspection needs is a
model somebody can answer for: which pictures it saw, with which settings,
whether the file does what the network did, how good it is on parts it never
saw, and who released it. The showcase and M8 gave the rules for the last
two (studies, locked partitions); training adds many ways to break them
without noticing.

## Alternatives

1. **An experiment tracker** (MLflow, Weights & Biases). A server and an
   account, or another store beside the dataset; numbers leave the part that
   can be traced, and none of them knows a frozen dataset version or a locked
   partition.
2. **A database in the application.** The command line, agents and a second
   program would need it too; files already are the way datasets work.
3. **Folders in the dataset** (chosen).
4. *For models:* keep the weights in a registry of their own with stages.
   Two kinds of models would exist, and workflows would need a second way to
   name one.

## Decision

**An experiment is a folder of the dataset** (`experiments/t0001`): a
definition that is complete and never changes, the contract of its data, and
a state that does. Whoever works on it says so every few seconds; somebody
who has been silent for a minute is gone, and a reader calls the experiment
interrupted. One training per dataset runs at a time. Numbers are given once:
models and studies name them after something was deleted.

**The service chooses the data, not the backend.** `Dataset::select_training`
refuses a locked partition before anything is read. Proposals are no labels
unless somebody says so, with a weight and a least score, and then the
contract counts them.

**A training metric promotes nothing.** A model goes from `exported` to
`compatible` when OpenVision's own runtime answers what the network answered,
to `evaluated` when a study exists of samples it was neither trained nor
chosen with, and to `approved` when a person says so. Each step is written
down with its author. If a file changes afterwards, approving is refused.

**A model is an ordinary model resource** (ADR 0049) with an ordinary
workflow. What made it is beside it, not in it: an installation that only
inspects needs the resource and nothing from here.

**Releasing changes no workflow.** It is a statement about a model. Which
model a workflow uses is written in the workflow, by path and checksum, and
changed there.

**A variant is a model of its own** with its own proof and its own studies.
Its ranges come from training pictures.

**Resuming is a new experiment** that names the checkpoint. It needs the same
data, classes, picture, architecture and parameters; more epochs are the one
thing that may differ. There is no pause: a backend would have to hold its
memory, and no frontend should show a button that does less than it says.

## Consequences

- A dataset with its experiments can be copied, and everything is still true.
- Checkpoints need room. A budget keeps the best, the last and a few; `clean`
  finds what nobody needs.
- What differs between two computers is visible (versions, device), not
  prevented. The same numbers are promised for the same computer only.
- Programs can train, export and evaluate with the permission to train. They
  cannot release, delete or let data leave the computer.

## Open questions

- Comparing over several datasets. A model found in another dataset has to be
  evaluated as a workflow there.
- Searching for parameters instead of listing them (M9). A sweep is the
  contract it can begin with: definitions in, experiments with numbers out.
