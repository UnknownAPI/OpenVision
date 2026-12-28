# ADR 0087: one comparison of two runs, and the result before the last change

Status: accepted (M9.4)

## Context

The live graph has to say of every node output whether a change alters it, with both
values, and to show the graph as it was ([specification](../specifications/m9.4-live-workflow-and-dataset.md),
sections 7 to 9). Experiments compared the outputs of the workflow only; recordings
list where values differ but not the values; a preview compared nothing; and the
document forgot its last result as soon as the next one came.

## Alternatives

- **Compare in the window.** It has the views of both results, but not the identity of
  values: it would compare what is printed, and a program or an agent could not ask.
- **Run the workflow as it was again** when somebody wants to see it. Simple, but looking
  back would cost a run, and with a camera or a file that changed it would not be what
  was there.
- **Keep every result of the history.** Undo has 200 steps; pictures of each are
  gigabytes for something people look at once.
- **One comparison, and one result kept** (chosen).

## Decision

**One comparison** (`ov_session::difference`) serves previews, experiments, two workflow
files and the document before and after its last change. For each node of either
workflow it gives what became of it on both sides (`ran`, `failed`, `skipped` with the
reason, `not_reached`, `absent`) and for each output `same`, `changed` or `unknown`.

- Sameness is `content_key`, the identity the cache uses. A value without one is
  `unknown`, never assumed to be the same. For pictures the identity holds pixels,
  place and origin; the number of pixels that differ is given beside it, so a picture
  that only lies elsewhere is `changed` with 0 pixels.
- Values are given as descriptions with their key. Pictures stay behind handles.
- `not_reached` is said only of nodes that did not run, that the changes cannot reach by
  the structure of the workflow, and only if both runs were given the same values. An
  output that was not asked for is listed as such and not reported as invalid.
- Nothing is compared with a result that is out of date: the preview says
  `no-current-result` in place of a difference.

**The result before** is what the document gave before the last change that can change
results: an edit, an undo or a redo. A new name or another place on the canvas is no
such change. It is there only if the document had run as it was then. After two changes
without a run between them there is none, rather than one from further back. The next
such change replaces it; a run with other inputs and closing the document release it.

It is kept as values, not as views, up to 512 MB counted once per buffer
(`Session::limit_result_before`). What has no room is described with its key, so that it
can still be told apart. Values inside subgraph runs are not kept.

**A preview ends at chosen nodes** with `up_to`, at the level `downstream` only: the
other levels already say how far they go. It uses `RunOptions::target` of the engine.

**The window asks once per run** (`Session::begin_last_change`): what was changed, the result before
and the difference, in one answer that belongs to one revision and one set of inputs. The comparison
runs off the session's lock and ends when a run, a change or another document overtakes it.
`DocumentState::waiting` names the nodes whose results are from before a change that can reach them;
a frontend does not work that out itself. A preview is compared only at the exact levels.

## Consequences

- An experiment file holds a description of every node output per run. Files from before
  open as they did and say that their nodes are not known (`nodes_known`).
- Telling values apart reads every pixel of what is compared. It happens where the preview
  runs, not while the session is locked; the last result is described once and used again
  for every following preview. `difference_from_before` is worked out where it is called.
- A renamed node is one that is gone and one that is new.

## Open questions

What the comparison costs beside the hand is measured with the other measurements of the
milestone (specification, section 52). The window asks for it after a run and for exact previews, not
for the quick look while a value moves; that cost is not measured yet.
