# ADR 0077 — Looking for better settings

Status: accepted (2026-12-13)

## Context

A workflow has thresholds, sizes, modes and models somebody chose. Trying
others by hand is slow, and it is easy to choose by the samples a final test
was meant for. A search has to know the types of the settings, use the numbers
an evaluation already defines, keep what failed, and change nothing by itself.

## Alternatives

1. **A library for hyperparameters (Optuna and others) over the command line.**
   Parameters are floats and strings there, its idea of a metric and its store
   are its own, and it needs Python. It can still be used through
   `ov eval` by whoever wants it.
2. **A search inside the engine.** The engine would know datasets and metrics.
3. **A service over `ov-eval`** (chosen): a trial is an ordinary study, kept in
   a folder of its optimization.

## Decision

**`ov-optimize`** depends on `ov-data`, `ov-eval`, `ov-session` and the engine;
nothing below knows about it. An optimization is a folder
`optimizations/o0001` of its dataset: an immutable definition, the workflow as
it was, a state, and one folder per trial with the study it is. The file
formats are versioned.

**Parameters are settings of the workflow**: an input, a constant or
configuration variable, or a constant of a node, also inside a function, and
one field of a structure. Values are numbers (linear, logarithmic, in steps, in
a unit), whole numbers, flags, choices of any literal (a mode, a model), or
computed from others. Types and the ranges of the nodes are checked when the
optimization is made. Rules between parameters and conditions for a parameter
are expressions of the workflow language. A combination that breaks a rule is
never proposed; one the workflow refuses is kept as rejected, without a run.

**Objectives are metrics of `ov-eval`**, those of extensions included. They are
never added up. With conditions (the levels of a robustness study) an objective
says which counts: one, the worst, a mean whose weights are written down, or
the spread; every condition stays visible, and a condition without a number
makes the objective undefined. Costs of outcomes are numbers the person gives;
none is assumed. Limits are gates of `ov-eval`; the share of runs without a
result is always limited, because parts that are never judged are never judged
wrongly.

**A search strategy** (`ov_core::search::SearchStrategy`, SDK 0.15) sees axes
and earlier results and proposes points. It sees no workflow and no sample. The
built-in ones are registered like an extension's: grid, random, local pattern
search, Bayesian (Gaussian process, expected improvement, hypervolume
improvement for several objectives, probability of meeting the limits) and
NSGA-II. Proposals are checked and panics contained. They depend on the seed
and the trials before alone, and a trial is written down before it runs, so a
search that was stopped continues as if it had not been.

**Samples of a locked partition are refused** by the service, when an
optimization is made and whenever it runs. The final test is another operation:
it needs a trial somebody chose with a reason, makes an ordinary study, and
counts samples and parts the search had seen. Searching on after it is
possible and recorded: the results are then no longer independent.

**Nothing is applied.** A choice gives a patch with the content hash of the
workflow it is for. Nodes with effects are refused during trials
(`EffectPolicy::Refuse`).

**Time is measured alone**: with a metric of time one trial runs at once, with
one worker and without results used again. Otherwise trials share a cache
(ADR 0075), so inference before a threshold is computed once.

## Consequences

- A trial can be looked at like any study, and two trials are compared sample
  by sample with the intervals `ov-eval` has.
- A trial costs a study: files for every sample. A search with thousands of
  trials on thousands of samples takes disk space.
- A change of the workflow, the version, a model or the software ends an
  optimization; trials before and after could not be compared.
- The Bayesian search models at most a few hundred trials well; it is cubic in
  their number.

## Open questions

- A search that gives trials few samples first and more to the good ones. The
  intervals of few samples are wide, and it needs a rule for what is compared.
- Trials on other computers.
