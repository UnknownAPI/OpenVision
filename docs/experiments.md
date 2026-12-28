# Experiments and previews

Two ways to see what a change does without changing the workflow. A **preview**
answers at once and leaves nothing. An **experiment** is a copy one works on
for as long as it takes, with runs to compare, from which chosen changes are
taken over on purpose. Both use the engine that inspects parts. Why:
[ADR 0079](adr/0079-experiments-and-previews.md).

## Experiments

```sh
ov experiment create part.ovflow.json filter.ovexp.json --name "other filter"
ov experiment change filter.ovexp.json --set threshold.threshold=90 -i image_path=a.png
ov experiment run filter.ovexp.json --base     # the workflow as it was
ov experiment run filter.ovexp.json            # the copy
ov experiment compare filter.ovexp.json 1 2
ov experiment promotion filter.ovexp.json      # what could be taken over, as a patch
ov experiment promote filter.ovexp.json --change 0 --expect-hash <content_hash>
```

- The workflow stays as it is until `promote`. The copy has no file of its own
  that could be confused with it: an experiment is a `*.ovexp.json` (format
  `openvision.experiment`, version 1) with the base, the copy, the values and
  the outputs of its runs.
- **No effects.** Nodes that write files, switch outputs or reach a network do
  not run. A program can give an experiment resources of its own that simulate
  them (`Experiment::simulate_with`).
- What the document has computed already is used again where nothing that
  matters changed ([performance.md](performance.md#results-used-again)).
- `compare` goes by the identity of values, not by how they are printed: the
  outputs of the workflow, and every node ([what differs](#what-differs)). It
  says whether both runs had the same values given.

**Taking over.** `promotion` compares the base, the experiment and the workflow
as it is now. A change is `ready`, `done` (the workflow says the same already),
or in `conflict` with what was changed in the workflow meanwhile. Conflicts are
never resolved silently. The chosen changes are one patch of ordinary edit
commands; they must compile, and they are one undo step in the editor.
`promote` writes the file only if it is as it was when `promotion` was asked.
A good result on a few images is no proof: a study on a dataset is
([evaluation.md](evaluation.md)).

An agent can do all of this but `promote`.

**In the window.** What is not saved can be set aside as an experiment, from the list of
changes in the *Workflow* panel or the commands: it is written to a file of its own
first, and only then the saved workflow is shown again (one step, which undo takes
back). The experiment is shown below, in a tab that is there while one is open: its changes,
the values of its runs, *Run both*, the outputs of both sides with what differs first,
and *Take over* for the chosen changes that are ready. They go into the open workflow as
one unsaved step. The Project Explorer opens the file again later.

**The copy in a tab.** *Edit in a tab* (or the command *Edit the experiment in a tab*)
opens the copy as a document of its own (`Experiment::edit_copy`): an ordinary editing
session, changed by edit commands with undo, run with the experiment's values and no
resources, so effects act on nothing. Its tab carries the experiment mark and names the
file it is kept in. Saving writes the copy and its values back into the experiment
(`Experiment::keep_copy`); it has no workflow file, so the workflow it began from is never
written. Its base and runs stay; the experiment shown beside the workflow is read again.

**Files used.** Every run keeps the files it read, with size and content hash
(`ExperimentRun::files`, from the recording of the run). The window lists them under
*Files used*, the base's beside the copy's, with those that differ first. A file that is
not a picture (a model, a calibration) is listed the same way.

**Cleaning up.** `experiments` lists the experiments of a folder (and the folders below
it) with size and date, oldest first; `experiment_delete` deletes the chosen ones. Every
path is checked before anything is deleted: it must be a `*.ovexp.json` of format
`openvision.experiment`, inside the folder, and no link (`not-an-experiment`,
`path-outside-folder`, `nothing-chosen`, `not-found`). Workflows and recordings are
never touched. In the window *Clean up…* (or *Clean up experiments…*) lists them, and a
question names every file before it goes. An agent cannot delete them (no MCP tool).

## Previews

```sh
ov preview part.ovflow.json --node threshold --set threshold.threshold=90 \
    -i image_path=a.png --to seen.png
```

| Level | What is done | |
| --- | --- | --- |
| `visual` | what the node draws from its settings; nothing runs | |
| `approximate` | the node alone on a smaller picture | never a measurement |
| `exact` | the node and what it needs | |
| `downstream` | what the changes may reach | |
| `full` | everything but effects | the only one that can be `authoritative` |

The answer says what was done: `level`, `reduction`, `ran`, `reused`,
`latency_ns`, `temporary`, and `authoritative` only for a `full` preview that
left nothing out.

**Approximate** needs the author of the node to say how its settings change
with the size of the picture (`ReducedPreview`,
[extension-sdk.md](extension-sdk.md#reduced-previews)). A node without that, or
a length that would vanish at the smaller size, is refused
(`preview-not-approximable`), not guessed. Grayscale, thresholds and the
smoothing and morphology nodes of OpenCV have it. Calibrated measurements do
not and will not.

**Up to chosen nodes.** `--up-to NODE` (`up_to`) with `downstream` runs what these nodes
need and nothing behind them; `left_out` counts the nodes nobody asked for. Other levels
refuse it (`preview-not-limitable`).

**Compared.** `--compare` (`compare`) adds `difference`: every node output against what the
document gave last, or, for a file, against what it gives without the changes and with the
same values, which is run first. A document that has not run as it is now has nothing to
compare with: `not_compared` is `no-current-result`. A drawing or a smaller picture is refused
(`preview-not-comparable`).

**Expensive steps before the one being tried** run once: moving a threshold
after a model does not run the model again, as long as its result fits into the
cache. While values are tried the window names the nodes whose results were reused
(*Not run again, results reused: …*), from `cache.outcome` of the preview's report.

**In an editor** a new preview cancels the one before, and an answer that is
late or of another revision is refused (`superseded`). A step that cannot
look at its cancellation is finished first. There is no promise of real time;
measured latencies are in [performance.md](performance.md#previews).

## What differs

```sh
ov preview part.ovflow.json --level downstream --set threshold.threshold=90 --compare -i image_path=a.png
ov compare old.ovflow.json new.ovflow.json --results -i image_path=a.png
```

There is one comparison of two runs ([ADR 0087](adr/0087-difference-of-runs-and-the-result-before.md)). For
each node it says what became of it on both sides, and for each of its outputs whether it is the same,
with both values:

| | |
| --- | --- |
| `same`, `changed` | by the identity of the values. For two pictures of one size also how many pixels differ; none may, when the picture only lies elsewhere |
| `unknown` | one of them cannot be recognised (a value of an extension without an identity), or the node was not asked for on one side |
| `ran`, `failed`, `skipped`, `absent` | what became of the node, with the error or the reason |
| `not_reached` | it did not run because the changes cannot reach it |

`differing`, `equal` and `not_asked` are the outputs of the workflow.

**The result before.** A session keeps what the document gave before the last change that can
change results (an edit, an undo, a redo) for one step, up to 512 MB:
`Session::result_before` shows it and `Session::difference_from_before` compares the last run with it;
neither runs anything. There is none if the document had not run as it was then
(`no-result-before`), and a run with other inputs releases it. An agent asks with
`compare_with_before` ([mcp.md](mcp.md)); the window uses `Session::begin_last_change`, which compares
off the session's lock and gives nothing when a run or another change overtook it
([desktop.md](desktop.md#what-a-change-did)).

## Interfaces

`Experiment` (`begin`, `set_aside`), `Session::preview`, `Session::begin_preview` in `ov-session`; the
operations `preview`, `compare_results` and `experiment…` of `ov_workbench` for the command line
and MCP ([mcp.md](mcp.md#work-on-workflow-files)).

## A value in the hand

A number pulled in the properties asks the same preview as *Try values* (`TryModel.hold`,
`letGo`), without a mode to begin or end: a quick look while it moves, where the node has
one; when it is let go of the value becomes one change of the document and the exact
result is asked for the new revision. It is shown, named a preview, until a run or the
next change. What the last run gave stays at hand: over the picture, beside it, and as *before: …* at an
output. A measurement through a calibration is previewed as it is measured, never on a smaller
picture: value, unit and uncertainty equal those of a run with the same change
(`crates/ov-cli/tests/calibrated_images.rs`). Nothing is asked before the first run, for nodes with effects or state, or
while something is typed.
