# ADR 0082: what explains something is contributed like a node

Status: accepted (M9.25)

## Context

Documentation lived in `docs/`: written for developers, not found from a node or
an error, and free to say what is no longer true. The window needs help where a
question comes up, examples and a tutorial; extensions bring nodes that need the
same.

## Alternatives

- **Web pages in a viewer**: no network is required of an industrial machine, and
  a page knows neither the chosen node nor the code of an error.
- **Texts in the frontend**: the CLI and agents would have none, and extensions
  could not add any.
- **Markdown with embedded actions**: content of third parties would reach
  something that interprets it.
- **A tutorial that overlays arrows and waits for clicks**: it breaks with every
  change of the window, needs a pointer, and checks gestures instead of results.

## Decision

- `ov_core::learning` defines entries as data, and `register_learning` takes them
  from any extension. `ov-learn` is one with `ov-core` as its only dependency.
- Texts are plain. There is no link, script or command in them; related entries,
  nodes and codes are named by id and checked.
- A tutorial step states **goals about the workflow**. `Session::steps_reached`
  answers which hold; nothing watches what a person presses.
- A demonstration is a workflow, carried out by a session of its own with effects
  refused and a budget. Its pictures are drawn by a function of the extension.
- Examples are copied before they are opened. The files are part of the program,
  with a limit per entry; what is larger says how it is obtained.
- What is said is tested: names, codes, examples, ranges, and the tutorial step by
  step.

## Consequences

- The program grows by the files of the examples (about 4 MiB).
- A renamed input or code breaks a test until its text is changed.
- Texts are in English and compiled in; a correction needs a build.

## Open questions

- Entries in several languages.
- A contribution from a file of a project, for the rules of one company.
