# ADR 0074 — Steps at the same time, and one budget of threads

Status: accepted (2026-12-13)

## Context

Plans ran step after step. Independent branches, the items of a list and the
samples of a dataset could use other processors, and so could the inside of a
node: a pattern search already split images into bands. If each of these
started its own threads, they would multiply.

A result must not depend on how many threads took part: not its values, not
which error is reported, not the order of the report, nor whether a limit was
reached.

## Alternatives

1. **A work-stealing pool (rayon).** A thread that waits for its parts takes
   other work meanwhile: a node could find itself interrupted by a node, with
   thread-local state (the copy counters, a library's) mixed up, and a step's
   time would include another step's. It also brings no shared limit for
   libraries with threads of their own.
2. **An async runtime.** The steps compute; they do not wait.
3. **A semaphore that is waited for.** Layers inside each other can then wait
   for threads that wait for them.
4. **A budget that never makes anybody wait** (chosen).

## Decision

**One budget for the process** (`ov_core::threads`). The calling thread is
always there; what is leased is extra threads. Asking gives what is free,
possibly nothing, and the asker then does the work alone. A library that has
threads of its own is counted (`occupy`).

**Steps run when what they wait for is over.** The thread that called `run` is
thread 0: it takes steps like the others and is the only one that calls the
observer, in the order the steps end. Helpers are invited only when there is more
than one step worth it: what a step took in earlier runs is remembered with the
plan, and below 50 µs it is not worth a thread. Where the plan has no branches,
or a run may use one thread, or is debugged, steps run in turn as before.

**Effects keep their order.** Steps with effects, and steps that look at the
world outside without naming what they read, keep the order of the plan among
each other. Two that only look do not wait for each other.

**Iterations run at the same time** only if none can see another: nothing is
carried, nothing stops the loop early, and there are neither effects nor state
in it. Results are joined in order; of several failures the one of the first
iteration counts. If the bounds of a loop could exceed the run's budget, it
runs in turn, so that a limit is reached where it always was.

**The report is that of the plan's order**, with when each step was ready and
started and on which thread. What was skipped, failed or cancelled is the same
whatever the number of threads.

`RunOptions::threads` is how many steps of a run may compute at the same time; 0 is
the process's capacity. Parts of a step and inference take from the budget of the
process (`set_capacity`), whatever the run says. `--threads` of `ov` sets both.

## Consequences

- `duration` of a run is no longer near the sum of its steps. Reports carry
  both (`busy_duration`), and the profiler separates them (ADR 0076).
- Small graphs pay for what the scheduler writes down: about 0.1 µs a step
  more than in M8.5 (`examples/performance`).
- A node may be moved to another thread between runs. `Node` was `Send`
  before; nothing new is asked of extensions.
- A subgraph that never ran runs in turn once: without times there is nothing
  to decide with.

## Open questions

- Priorities between runs, for several cameras on one computer (M10, M11).
- Devices as a resource to be leased, when a workflow uses more than one.
