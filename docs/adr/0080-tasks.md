# ADR 0080 — One lifecycle for work that takes long

Status: accepted (2026-12-13)

## Context

Trainings, optimizations, studies, imports and previews each had progress and
cancellation of their own. Nobody could see what runs, two of them could ask
for the same GPU, and a closed program left records that said "running".

## Alternatives

1. **A job queue service.** A daemon to install, run and secure, for a program
   on one computer.
2. **Each service its own.** What there was.
3. **A coordinator that knows nothing of the work** (chosen).

## Decision

**`ov-tasks`** runs functions that take a `Watch` (the progress and
cancellation the services had already). It gives them an identity (`k0001`,
never given twice), a status, a priority, and places: so many at a time, so
much memory as far as they say, one per inference backend unless told
otherwise. Interactive work has places of its own and asks for threads before
the others (`ov_core::threads::urgent`). This is an order, not a promise of
time.

**The authority stays where it was.** The record of a task points to its result
(a study, a trained model); it is not a second registry of resources, and
deleting records loses no result.

**Cancelling is asking.** The status is `cancelling` until the work has
stopped. Nothing is killed except worker processes, by the service that started
them and that always ended them.

**Nothing runs after the program.** Records can be kept in a folder of the
project (`.openvision/tasks`), with a heartbeat per program. A task whose
program has gone is `interrupted`, found out by whoever looks. What can be
continued says so itself: an optimization and a study resume from their files.

**Of requests that replace each other the last counts** (`Latest`): it waits
for a pause, runs one at a time, asks the running one to stop and forgets those
in between.

**One line where the work is done** (`tracked`). The services of datasets,
studies, optimizations and trainings make their long operations tasks, so that
they are tasks whoever asks. A program has one `Tasks` per folder. Where no
record can be written, the work is done all the same.

## Consequences

- A program sees and can stop tasks of another program using the same folder,
  by asking through a file; the other looks at it a few times a second.
- Memory needs are what a task says. Wrong numbers make wrong plans, not
  crashes by themselves.
