# Version control

A project is a folder of files, and git can keep their versions. OpenVision asks
the git that is installed and says what its answers mean: not which lines of a
workflow changed, but which values, connections and outputs
([ADR 0083](adr/0083-git-as-it-is-installed.md)). Without git or a repository
everything else works as before.

## What is done and what is not

| Done here | Left to git |
|---|---|
| branch, distance to the upstream **as last fetched**, changed files | fetch, pull, push |
| staging and leaving out, a proposed message, commits | switching, creating, deleting branches |
| history of the folder or of one file, also under earlier names | merging, rebasing, resetting |
| any two versions of a file compared by meaning | giving changed files up |
| a conflicted workflow decided change by change | other conflicted files |

Nothing happens by itself: no fetch, no stage, no commit. The network is never used.

## In the window

*Versions* in the selector of the left panel:

- **Changed** and **In the next commit**: `+` and `−` move a file from one to the
  other. Opening a row says what differs; *Show in the graph* opens the workflow,
  marks the differences, and each can be made as it was: an ordinary change that
  can be undone and is saved only when one saves.
- **The message** is proposed from what is staged (the same files always give the
  same words; no language model is involved) and is there to be changed. What one
  wrote is never replaced.
- What would surprise is said: open files with unsaved changes, which git cannot
  see; files staged outside this folder, which a commit has too; staged files the
  project has problems with.
- **History**, of everything or of the open workflow (*Earlier versions of this
  workflow* in Ctrl K), with *compare with now* for every workflow of a commit.

The Project Explorer marks files that are not as committed.

## Commits

A commit has what was staged when one looked: `git_commit` takes the `index` of the
status or the proposal and refuses (`git-index-changed`) when another program staged
something since. Hooks, signing, identity and ignored files are as git is configured.
If a hook refuses, its words are shown and everything stays staged. Over MCP no
commit can be made: a hook runs programs, and a commit is a person's statement.

## Conflicts

When a merge stops at a workflow, *Decide…* reads its three versions (the common
one, this branch's, the other's) as workflows:

- what only one side changed goes together;
- what both changed differently, or what one needs and the other took away, is asked,
  one change at a time.

The result is checked as a workflow before anything is written. If it could not run,
the answer says why and the file stays as git left it (`conflict-undecided`,
`merge-invalid`). It is not staged: run it first. **That two changes fit together does
not mean that the inspection is right**, and this is no complete automatic merge: a
conflicted layout whose workflow is not in conflict, and every other kind of file, are
decided with git.

## Which history is which

| | Holds | Ends |
|---|---|---|
| Undo | every change of an open document | when it is closed |
| *Changed since it was saved* | the document against its file | when saved |
| Commit | files of the folder, with a message | never, in git |
| Frozen dataset version, numbered model | published data and evidence ([datasets.md](datasets.md), [training.md](training.md)) | never |
| Experiment | changes set aside, and their runs ([experiments.md](experiments.md)) | when its file is deleted |
| Branch | a line of commits | in git |

They do not replace each other: a commit approves nothing, and an experiment is no branch.

## Interfaces

`ov git status|log|show|branches|compare|take|stage|unstage|propose|commit|conflict|resolve`,
and the operations `git_*` of `ov_workbench` for the window and MCP
([machine-interface.md](machine-interface.md)). `ov-git` asks git: with fixed arguments,
without a shell, without external diff programs or file-system monitors, for at most
30 seconds where nothing is written. Versions are `head`, `index`, `working` or a
commit's hexadecimal id; names, ranges and options are refused. Paths stay in the
folder. A file above the limit, or one that is a Git LFS pointer, is said to be so.

An earlier version is taken out into the temporary folder of the system together with
the files that belong to it by name (the layout, a pattern's picture); files it refers to
by other names are not, so it can be compared but not always run.
