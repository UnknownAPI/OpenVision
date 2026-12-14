# ADR 0078 — Looking at a run that is over

Status: accepted (2026-12-13)

## Context

A part was rejected an hour ago, or one component of a thousand failed. The
report of a run says which nodes failed; the values they had are gone with the
next run, and running again triggers cameras and outputs again and may not show
the same. A trace of a large workflow is too long to read for one component.

## Alternatives

1. **Run backwards.** Nodes of third parties and native libraries cannot undo
   what they did, and state that was never kept cannot be worked out.
2. **Log everything always.** Images of every step of every run fill a disk.
3. **Keep what one run made, within a budget, when asked** (chosen).

## Decision

**A recording** (`ov_engine::Recording`, format `openvision.recording`) holds
the workflow with its content hash and revision, inputs and variables, how it
was run, the files it read with their hashes, the versions of engine and
extensions, the machine, every event with its identity, times and errors, and
the values of nodes. Made from a report and the values an observer was given;
it costs nothing to a run that is not recorded.

**It is bounded**: which values (none, around failures, all), of which nodes,
images or not, how many bytes, how many events. Shared memory is counted once.
What a budget left out is counted and named at the value itself (`left_out`),
with the description and the identity of the value still there.

**Looking at it executes nothing.** `Recording::at(event)` gives the event, the
runs around it and the values of the same graph that were there, and lists the
nodes whose values were not kept. There is no "step back": a recording is
evidence, and what is not in it is said to be missing.

**Running it again is something else** (`Recording::again`): the recorded
workflow with the recorded inputs, effects refused, to compare with
`differences`. It needs the values that were given and refuses without them.

**Events are identified by a path** (`each[2]/positive`): node, role, case,
iteration and attempt of every run around it. `find_events` answers a query by
path, node, function, status, iteration and depth in pages, so that nobody
loads a trace to find one failure.

Saved, a recording is a folder: `recording.json` and the pixels beside it, one
file per distinct image. The JSON is written last. Reading checks file names
and sizes; types that are not registered stay descriptions.

## Consequences

- Values without a literal form that are no images (a model, a tensor) are kept
  in memory and become descriptions in a saved recording.
- Files that changed between the run and the recording have the later hash: the
  hash is taken after the run. A cache key is taken before; a difference shows
  when the run is repeated.
- Trace limits apply first: an iteration the report only counted cannot be in
  the recording, and is counted there too.

## Open questions

- Recording continuously into a ring while a line runs belongs to M12, with
  the rules for how long images of parts may be kept.
