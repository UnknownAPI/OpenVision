# ADR 0091: what the assistant changes is a proposal until a person accepts it

Status: proposed (M9.5, awaiting the owner's review of the specification)

## Context

ADR 0018 and ai-native-architecture.md planned that an embedded agent works on an
isolated copy and that the person accepts or discards its change as one undoable
step. Patches (ADR 0020), dry runs (`check_patch`), experiments (ADR 0079) and the
semantic comparison exist.

## Alternatives

- **Direct edits with undo**: the person sees changes appear in the document they
  are working on and reverts afterwards; mixes with their own edits.
- **A copy of the file**: a second file to reconcile.

## Decision

- A proposal is a patch with its document, base revision, `check_patch` result, the
  semantic difference and, if run, results on a copy (an experiment).
- Accepting applies it with `transact(base_revision, …)`: one revision, one undo step;
  a changed document refuses it (`stale-revision`) and the person's work stays.
  Rejecting changes nothing.
- In interactive mode a small edit the person asked for in the same turn may apply
  directly, still with its revision and as its own undo step.

## Consequences

- The window needs a proposal card with the semantic difference; the comparison of
  M9.25 provides it.
- The same proposal object serves annotations and regions (their own commands).
