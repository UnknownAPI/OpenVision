# ADR 0083: git as it is installed, and files compared by what they mean

Status: accepted (M9.25)

## Context

Workflows are text files people already keep in git. A textual difference of one
does not say what changes in the inspection, and a textual merge can produce a file
that is no workflow.

## Alternatives

- **A library** (`libgit2`, `gix`): no program needed, but hooks, signing,
  credential helpers, filters, sparse checkouts and configuration would be ours to
  get right, and `libgit2` is another native library to ship.
- **A history of our own**: a second truth beside the repository people share.
- **A merge driver** registered in git: it would change how git works for a
  repository, unasked.
- **Accepting every textual merge that parses**: valid JSON can be a broken workflow.

## Decision

- `ov-git` asks the installed executable, with fixed arguments and no shell, and
  reads the formats made for programs. Git stays optional.
- What is offered reads, stages, unstages and commits. What can lose work or needs
  the network is left to git.
- `ov_workbench` compares versions with the comparison that is there for workflows
  and resources. A version is taken out into a temporary folder, so that
  everything that takes a path can use it.
- A commit states which index was looked at.
- Conflicts are decided as changes, each an edit command; the result is validated
  before it is written, and never staged by that.
- An agent may stage and propose, not commit.

## Consequences

- Behaviour follows the installed version of git (2.26 or later is needed).
- The tests need git. They make repositories of their own in the temporary folder.
- Copies of earlier versions stay in the temporary folder until the system clears it.

## Open questions

- A view of dataset and model files in a commit: today their lines, or only that they
  are binary.
