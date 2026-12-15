# Learning

What explains OpenVision is part of OpenVision: it is on the machine, works
without a network and without a language model, and is found by the same words in
the window, with `ov learn` and through MCP.

## What there is

| Kind | |
| --- | --- |
| Path | Ordered steps towards one goal, each saying why it comes. |
| Comparison | One question and several methods: when to choose each, what it needs, where it ends. |
| Guide | How something is done. |
| Tutorial | Something one does, step by step, in a workflow of one's own. |
| Example | Files that open and run as they are, in a copy. |
| Concept | A term of the trade, what it is for and how it fails. |
| Node | How an algorithm works, when it suits, its parameters, common mistakes, accuracy, computation time and alternatives. Every node has a page: its definition comes from the catalog. |
| Problem | What a code of a diagnostic means, why it happens, what to do. |
| Demonstration | One value to change on a drawn image, computed by OpenVision nodes. |

An entry may have a **figure**: shapes as data in the tones of the theme,
described for those who cannot see it ([ADR 0085](adr/0085-learning-center.md)).
The figures of `ov-learn` are computed from what they show (`src/figures.rs`).

Parameter notes say what a higher and a lower value does and where it stops
being useful. They recommend no number: which one is right depends on the
images. Texts claim no accuracy or speed that was not measured; where a number
is given, it is arithmetic (an angle error over a distance, an overlap of two
boxes), not a performance figure.

**Examples** say what stands behind them (synthetic, real images, trained model,
illustrative, independently validated), their licence and where their pictures
come from. None is fit for production as it is, and the page says so. What an
example needs and OpenVision does not bring is named with its size, licence and
how one gets it; nothing is fetched when a page is opened.

**Demonstrations** are small workflows with one value to change, carried out by
the same nodes as any inspection on a picture that is drawn. They run without
effects, files or network, with a budget, and have no part in the open document.
If a node is missing in a build, the page says which instead of a picture.

**Tutorials** are done in the window. A step has goals about the workflow, its
last run and what is looked at (a node is there, two are connected, an input
has a value, the outcome is a rejection, the file is saved), and is done when
they hold, however a person got there. Any step can be skipped, read again or
begun anew. The tutorial has a folder of its own in the data folder of the
program; *Begin again* takes a new one and leaves the old one alone. That a test
can do a tutorial shows that its steps are possible, not that people understand
them.

## In the window

The **Learning Center** is a place like the studios: *Learn* among the places,
*Learning Center* in the command palette, or the expand button of the panel. It
has a navigation by section (learning paths, choosing a method, algorithms,
concepts and guides, demonstrations, examples and tutorials, troubleshooting),
search, the page, and an outline of the page in wide windows. Paths show which
of their steps were viewed; a page that is a step shows its path and the next
step. Alt+Left goes back through its pages.

*Learn* is also one of the subjects of the panel on the left, for help beside
the work. Nothing is read for it before it is looked at. It is reached from where
a question comes up:

- **F1** explains the chosen node, also from its properties;
- the name of a property opens what it does, with more, less and what to mind;
- a code under *Problems* leads to its explanation, where there is one;
- **Ctrl K** finds guides, concepts, problems and examples; `?` finds only them;
- an empty graph offers the tutorial and the examples until it is told not to.

In the studios it lies beside the work instead.

## For programs

| Operation | `ov` | |
| --- | --- | --- |
| `learn` | `ov learn <words>` | entries and nodes, the best first |
| `learn_about` | `ov learn node:std.image.threshold`, `ov learn code:image-not-found` | one page |
| `learn_copy` | `ov learn <id> --copy DIR` | the files of an example; a file that is there stays |

## For extensions

`Registrar::register_learning` takes a `LearningContribution`: an entry with its
text, its files and the picture of its demonstration. `ov-learn` uses nothing
else. The id begins with the first segment of the extension's id; paths stay below
the folder of the entry; an example without licence, source and labels, a step
without a goal or a demonstration without a picture is refused when the
extension is loaded. Texts are shown as plain text: nothing in them is
carried out or opened. Several extensions may say something about the same node.

`crates/ov-cli/tests/learning.rs` checks the content against the program: that
nodes, inputs, codes, related entries, alternatives, path steps and compared
options exist (or are missing from this build only), that every demonstration runs over
its range, that every example opens and runs from its copy, and that the
tutorial can be done as it says.

Decisions: [ADR 0082](adr/0082-learning-as-contributions.md),
[ADR 0085](adr/0085-learning-center.md).
