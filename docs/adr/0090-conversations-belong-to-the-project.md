# ADR 0090: conversations belong to the project, apart from engineering state

Status: proposed (M9.5, awaiting the owner's review of the specification)

## Context

Assistant conversations refer to workflows, runs, images, studies and models, and
must be resumable and reviewable. They must never hold keys, must not become a second
source of engineering truth, and deleting one must not delete engineering work.

## Alternatives

- **In the window's memory**: lost with the profile, not shared with the project.
- **Inside workflow or dataset files**: mixes conversation with semantics; the
  workflow format stays semantic (invariant 5).
- **Storing the provider's full exchange**: holds private reasoning and large images.

## Decision

- Conversations are files of their own format (`openvision.conversation`, versioned,
  migrated) under the project's `.openvision/assistant/`, written with
  `write_replacing`.
- They hold what the person saw, tool calls with bounded results, references with
  revisions and hashes, proposals and their outcome, approvals, provider and model,
  usage. Not keys, not private reasoning, not image pixels.
- Deleting a conversation deletes only that file. Experiments, models and studies the
  assistant made live in their own services and stay.

## Consequences

- A project folder under version control can carry its conversations, or ignore
  them; the default `.gitignore` of new projects ignores them.
- Resuming compares revisions and marks what changed.
