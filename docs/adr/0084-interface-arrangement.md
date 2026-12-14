# ADR 0084: the arrangement of inputs and outputs is part of the workflow and of no run

Status: accepted (M9.25)

## Context

Inputs and outputs are maps by identifier, so they were always shown in alphabetical
order, also as the ports of a function. A person setting up a workflow with twenty
inputs wants the part's dimensions first, the limits together and the fine tuning out
of the way. They could not be renamed either.

## Alternatives

- **A list instead of a map.** Order would be the file's structure: every reference
  by position, every merge and every older build would be affected.
- **A position on each declaration.** Two people inserting in different places
  conflict on numbers; a group has no place of its own.
- **The layout file.** It is an editor's and not shared: a function's callers would see
  another order than its author.

## Decision

- `Workflow::interface` and `Subgraph::interface` list sections (a title, whether it
  is advanced, its members) for inputs and outputs. What they leave out follows
  alphabetically; what they name and nothing declares is ignored.
- Everything goes by identifier, as before. The compiler makes the plan without the
  arrangement and applies it only to the definitions it publishes, so identity, caches
  and results cannot depend on it (`how_inputs_and_outputs_are_arranged_is_no_part_of_the_plan`).
  `InputDefinition::group` gives registered nodes the same headings.
- The format becomes version 6, and a file is written in the oldest version that holds
  it. A workflow that arranges nothing stays version 5, byte for byte.
- `arrange_interface` replaces the arrangement; a comparison reports it as a part of
  its own that does not change the meaning. `results_revision` of the document tells
  such a change from one that can change results.
- `rename_workflow_input` and `rename_workflow_output` rewrite every reference within
  the workflow, callers of a function included, and are refused where a node would
  get other ports than the renamed one.

## Consequences

- Older builds read every file that arranges nothing and refuse the others by version.
- Two people who both arrange the same side differently decide between them when merging.
- A rename does not reach tests, studies and programs that name the input from outside;
  the editor says so.

## Open questions

Variables have a display name and no arrangement.
