# ADR 0065 — Measurement uncertainty and conformance

Status: accepted (M7-H, M7-I).

## Context

A length in millimetres invites trust. A reader must see whether there is a
value at all, how uncertain it is, and what nobody evaluated. The residual of
a calibration is easily taken for the accuracy of a measurement; it is not.
Invariant 9 keeps a rejected part and an invalid inspection apart; between
them now lies the case the uncertainty leaves open.

## Alternatives

1. **A quantity and an optional number beside it.** Loses sources, missing
   features and the calibration.
2. **An error for every measurement that cannot be made.** One missing hole
   would end the inspection of the others.
3. **One record per measured quantity** (chosen).
4. A general uncertainty type that every expression carries along. Far larger
   than needed; correlations would be lost without a symbolic graph.

## Decision

**A result is a record** (length, area, angle): status, reason, value,
standard and expanded uncertainty, budget, what was not evaluated, method,
calibration, positions. It has a value exactly when its status is `valid`;
the type enforces that. A missing feature is a status, a calibration that is
not physical an error.

**The budget** follows the model of the GUM (JCGM 100): sources of type A or
B, each with a standard uncertainty, a sensitivity and a distribution;
independent ones in quadrature, those of a correlation group added first.
Sensitivities come from differences of the measurement itself, so that every
measurement and every mapping, an extension's too, is covered by one
implementation. Monte Carlo (JCGM 101) is the alternative where the model is
curved; its seed is recorded.

**Calibration parameters** enter through `PlaneMapping::sources` and
`perturbed`: a mapping gives itself with its parameters moved by standard
deviations along independent directions, so that their correlation is kept.
A mapping that cannot do that is listed as not evaluated.

**Unknown is not zero.** A source known to exist but not evaluated is listed
in `not_evaluated`. The localisation of features has no default: it must be
stated. A contribution of 0 is refused.

**A decision** takes a record, limits and a rule, and gives one of four
outcomes: `pass`, `fail`, `indeterminate`, `invalid`. The rules follow the
idea of guard bands (ISO 14253-1, JCGM 106); the names do not claim
compliance. The default is the uncertainty interval, because it hides least.
A missing uncertainty is indeterminate unless the workflow asks otherwise;
`require_complete` extends that to an incomplete one.

**A surface above the calibrated plane** gets a calibration of its own
(`Calibration::at_height`), not a correction inside each measurement: every
node then works on it unchanged, and the result names what it was measured
with. The height is stated with its uncertainty, which joins the covariance.
The derived calibration drops the validation of the original, because nobody
compared it with anything.

**Form and place** (roundness, straightness, parallelism, position) are the
width of a band holding every position. They say beside the value what noise
alone gives, because that value is never 0. They are not an evaluation after
ISO 1101.

**A moved camera** is told by marks compared with their places
(`check_marks`), with three answers: unmoved, moved, not known. It changes no
calibration: what follows is the workflow's decision.

## Consequences

- A workflow must handle four outcomes. That is intended.
- Uncertainty is stated for the measurement nodes only. Arithmetic on their
  values drops it.
- The numbers are as good as the stated inputs. Nothing here makes a
  measurement traceable.

## Open questions

- Degrees of freedom and the coverage factor for few observations.
- Correlation between several results of one image (they share a
  calibration). The uncertainty of their difference, taken
  without it, is usually too large.
- Gauge studies.
