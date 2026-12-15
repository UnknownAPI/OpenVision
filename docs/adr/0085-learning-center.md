# ADR 0085: the Learning Center as a place, figures as data

Status: accepted (M9.25)

## Context

ADR 0082 made explanations contributions of extensions, shown in a side panel
beside the work. Read there, long pages were cramped, there was no way through
a subject, no help in choosing between methods, and nodes were explained by
their one-paragraph catalog descriptions. The M9.25 brief asks for learning
paths, method selection, visual explanations, parameter references, common
mistakes, accuracy and performance considerations, offline and with extension
content preserved.

## Alternatives

- **A larger side panel**: still shares the window with the graph and the
  properties; tables and figures do not fit.
- **A web documentation site bundled as HTML**: separate from the catalog and
  the session, so it can claim what the program no longer does, and extensions
  could not add to it without shipping markup.
- **Images (PNG, SVG files) as figures**: do not follow the theme, cannot be
  checked, and SVG from extensions is markup that would be interpreted.
- **Progress as a learning record (quizzes, completion)**: would claim
  understanding that nothing measures.

## Decision

- The Learning Center is a **place** like the studios: it fills the window, is
  reached from *Learn* among the places, the command palette and the side
  panel's expand button, and is left for the workflow or a studio. Going back
  and forth (Alt+Left, mouse buttons) covers its pages. F1 and the help beside
  a property stay in the side panel and show the same page.
- Two new kinds of entry: **paths** (ordered steps, each naming an entry or a
  node with why it comes) and **comparisons** (one question, several options
  with when to choose each, what each needs and where it ends). Demonstrations
  became a kind of their own.
- Entries gained `method`, `suited`, `unsuited`, `mistakes`, `accuracy`,
  `cost`, `alternatives` and `topic`. What they name is checked by
  `tests/learning.rs`; an option or step this build does not have is shown as
  missing, not hidden.
- A note on a node is part of the node's page: one page per node, with the
  catalog definition (inputs with type, default, range, options), the notes and
  the demonstrations that use it.
- **Figures are data**: lines, boxes, discs, dimensions, text and pixel grids in
  named tones (`FigureTone`), drawn by one frontend component in the colours of
  the theme. Nothing in them is interpreted. `ov-learn` computes what its
  figures show (a profile and its derivative, an eroded grid, distributions)
  instead of sketching them. A figure with more than `MAX_FIGURE_SHAPES` shapes
  or a non-finite number is refused when the extension is loaded.
- Progress on a path records **which steps were viewed**, nothing more, and
  says so.

## Consequences

- The example extension contributes a figure, a mistake and an alternative with
  `ov-core` as its only dependency.
- Texts are written in the terms of the trade and say what is not known; a
  figure's caption states what to notice, its description what it shows.
- Node descriptions in the catalog are the reference part of each page, so their
  wording matters as much as the notes.

## Open questions

- Pages of extensions are listed under the same sections; whether an extension
  may add a section of its own is undecided.
- Search ranks by fields and word positions only; no stemming or synonyms
  beyond `also`.
