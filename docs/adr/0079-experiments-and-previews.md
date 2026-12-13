# ADR 0079 — Trying something out without changing the workflow

Status: accepted (2026-12-13)

## Context

People change a value, run, look, and change it back. The saved workflow is
then whatever the last attempt left, what was computed is computed again, and a
slider on a heavy filter cannot follow the hand. A second, "light" engine for
trying would answer differently from the one that inspects parts.

## Alternatives

1. **A scratchpad engine or a second format.** Two meanings of one workflow.
2. **Branches of a version control system.** Files only, no run values, no
   answer while dragging, and conflicts in lines of JSON.
3. **A copy of the session, and the engine as it is** (chosen).

## Decision

**An experiment** works on `Session::fork`: the same registry and cache, files
found in the same folder, a copy of the workflow and the layout, no file of its
own and no resources. So nothing it does can save over the document or act on
anything, and what the document computed is used again. Its runs are runs of a
session. The document as it was (the base) can be run beside it, and runs are
compared output by output by the identity of values, never by their text.

**Effects need permission that cannot be given by accident.** Nodes with
effects are skipped. `simulate_with` gives the experiment resources of its own
and lets them run; the caller says that those are a simulation.

**Nothing is taken over by itself.** `promotion` compares three versions by the
identifiers of nodes, ports, variables, interfaces and functions: base,
experiment, document. A change is ready, done (the document says the same), or
in conflict with what the document changed since. The chosen ones become a
patch of ordinary edit commands against the revision that was looked at, must
compile, and are one undo step. A conflict is never resolved silently. Saving
stays with the person.

**A preview** carries edits and run values in a request and runs a changed copy
through `ov-engine`, with the cache of the session, effects refused and an
optional time limit. Its level says how much is done: `visual` (draws, runs
nothing), `approximate`, `exact` (one node), `downstream` (what the changes may
reach), `full`. Only `full` that left nothing out is `authoritative`. A request
names a revision; a later preview cancels the one before, and an answer that is
not the latest, or of another revision, is refused.

**Approximate means the node alone on a smaller picture**, and only its author
can say what that means: an extension registers a `ReducedPreview` for a node
(`ScaledInputs` covers lengths, areas and masks). The host finds what the node
reads (`InputProbe`: the run stops before it), reduces the pictures so that
their spatial mapping stays true, asks the provider to adjust the rest and
compiles a workflow of this one node. A node without a provider, or a length
that would vanish at that size, is refused (`preview-not-approximable`), not
guessed. Measurements on calibrated images have no provider.

## Consequences

- Results of previews are in the cache under their own keys: going back to a
  value tried before costs nothing.
- A node that cannot look at its cancellation token is finished before the next
  preview starts; `ov_tasks::Latest` runs one at a time.
- An experiment is saved with its workflow and the outputs of its runs, not
  with their pixels; a recording holds those.
