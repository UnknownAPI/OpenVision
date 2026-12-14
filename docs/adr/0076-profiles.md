# ADR 0076 — Where the time and the memory of a run went

Status: accepted (2026-12-13)

## Context

A report gives every node a duration. With steps at the same time the sum says
nothing about how long a run takes, and a node that is slow may not matter. An
image handed to ten nodes looks like ten images.

## Alternatives

1. **A sampling profiler.** Shows functions, not steps of a workflow, and needs
   rights and tools on the machine. Good for the inside of a node, beside this.
2. **Numbers measured in a special mode.** What is measured is then not what
   runs.
3. **Derived from the report every run makes** (chosen), with an observer for
   what the values hold.

## Decision

**A profile separates** the time that passed, the time in which any step ran,
the work of all steps added up, and the rest, which is the engine's. For every
node at every place it gives how often it ran, was reused, failed or was
skipped, with its own work without that of the steps inside it.

**The longest way** through the workflow, by what the steps took, is what
limits a run with enough threads. It is computed from the dependencies, not
from what happened to be last in one run. Work divided by it is the speed-up no
number of threads exceeds.

**Memory is counted once per buffer.** `logical` is what the values would need
if nothing were shared, `backing` what is there. A value of an extension that
does not say what it holds is counted as unmeasured, not as zero.

**Copies are counted where they are made**, by kind, per thread, and given to
the step that made them.

**What is not measured is listed with the reason**: processor time per step
(Windows counts it in steps of 15.6 ms), the memory of native libraries, what
happens inside a device.

Traces are written in the Trace Event Format, which browsers and Perfetto open.

## Consequences

- Timing costs two readings of the clock per step, always on.
- Looking at values costs time after each step; a run that is timed for a
  comparison is not watched at the same moment.

## Open questions

- Events of devices, when a backend reports them.
