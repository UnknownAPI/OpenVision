# ADR 0073 — The plan as data

Status: accepted (2026-12-13)

## Context

A compiled plan decides what runs, what waits for what and what can be left
out. None of that could be seen from outside: an engineer asking why two
branches do not run at the same time, or why a result is computed again, had
to read the engine. Later milestones package validated workflows and need to
say what a workflow requires to run.

## Alternatives

1. **Serialize the plan itself and run what was read.** The plan holds
   instances, factories and resolved types of the registry it was made with. A
   second authoritative form of a workflow beside its file would have to be
   kept compatible. Refused; the file stays the source of truth.
2. **Log lines.** Not something a program can act on.
3. **A derived, read-only description** (chosen).

## Decision

`Plan::describe()` gives a `PlanDescription`: for every step its stage, the
steps it waits for and why (`needs`: it reads them or is ordered after them;
`effects`: one of the two acts on the world and the other may see it), its
capabilities, whether its result may be used again and if not the reason, the
inputs fixed in the workflow, its subgraphs with the steps that run once for a
whole loop, and whether the iterations of a loop may run at the same time.

**A plan has an identity**: a key of everything that can change what it
computes, with the versions of the engine, the extensions and the backends.
Names, descriptions and layout are no part of it. Two plans with one identity
compute the same.

**Nothing reads a description back.** What runs is always compiled from the
workflow file.

## Consequences

- The description is as good as the capabilities extensions declare. A node
  that says it is deterministic and is not will be described, and treated, as
  deterministic.
- The identity changes with every version of any extension that is loaded, also
  of one the workflow does not use. That errs on the side of computing again.

## Open questions

- Which parts a packaged workflow has to carry is decided with packaging.
