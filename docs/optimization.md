# Looking for better settings

`ov optimize` varies settings of a workflow, evaluates every combination on
samples you develop with, and shows the trade-off. The workflow file stays as
it is; what you get is a patch. Why it is built this way:
[ADR 0077](adr/0077-optimization.md).

## A first search

You need a dataset with a frozen version ([dataset-studio.md](dataset-studio.md))
and a workflow. `ov optimize parameters inspect.ovflow.json` lists what could be
varied. Then write down what you want:

```json
{
  "name": "Fewer good parts rejected",
  "evaluation": {
    "name": "trial",
    "version": "v0001",
    "query": {"condition": {"is": "partition", "partition": "val"}},
    "predictions": {
      "from": "workflow", "path": "inspect.ovflow.json",
      "outputs": [{"output": "accepted", "becomes": {"as": "annotations", "classes": {"true": "good", "false": "bad"}}}]
    }
  },
  "parameters": [
    {"id": "level", "at": {"is": "input", "input": "level"},
     "values": {"are": "integer", "minimum": 20, "maximum": 220}},
    {"id": "area", "at": {"is": "constant", "node": "blobs", "input": "min_area"},
     "values": {"are": "number", "minimum": 1, "maximum": 1000, "logarithmic": true}}
  ],
  "objectives": [{"metric": "acceptance.false_rejection"}],
  "requirements": [{"gate": {"metric": "acceptance.false_acceptance", "maximum": 0.0}}],
  "budget": {"trials": 60}
}
```

```sh
ov optimize run plates @search.json          # writes it down and searches
ov optimize analyze plates o0001             # candidates and how sure they are
ov optimize trials plates o0001 --usable
ov optimize compare plates o0001 1 17        # sample by sample
ov optimize select plates o0001 17 "no dust" --patch better.ovpatch.json
ov optimize evaluate plates o0001 17 --where '{"is":"partition","partition":"test"}'
ov patch inspect.ovflow.json better.ovpatch.json
```

The first trial is the workflow with the settings it has. Interrupt a search,
or `ov optimize stop` it from elsewhere: every trial stays, and `run` goes on.

## Parameters

| `values` | What varies |
|---|---|
| `number` | any number between two ends; with `step`, `logarithmic`, or the `unit` of a quantity |
| `integer` | whole numbers; a minimum of 3 with a `step` of 2 gives odd ones |
| `flag` | true and false |
| `choice` | one of the values listed: modes, models, calibrations |
| `computed` | what an expression of earlier parameters gives: `"inner + 4"` |

- `at` is an input, a `variable` (constant or configuration) or a `constant`
  of a node, with `function` inside a function. `field` varies one field of a
  structure. What is computed in the workflow cannot be varied; vary what it is
  computed from.
- `when` says when a parameter matters (`"method == \"adaptive\""`). Otherwise
  it keeps what the workflow has.
- `rules` keep combinations out: `"inner < outer"`, `"size % 2 == 1"`.

A value of the wrong type or beyond the range of the node is refused before
anything is written.

## Objectives and limits

An objective is any metric of the [evaluation](evaluation.md), also an
extension's. Several are never added up: you get the trials nothing is better
than in every respect. `aim` is `lowest`, `highest` or `{"near": 0}` where the
metric itself does not say what is better; without it the search ends at its first
trial (`objective-without-aim`).

`cost.mean` needs `options.costs` of the evaluation, in your numbers: what a
defective part accepted, a good one rejected, a review and a failed run cost.
Give `defective_share` of your production too, because a dataset usually has
far more defects. `time.*` is measured with one trial at a time and nothing
used again. `memory.*` is what the values of a run hold, not the process.

`requirements` are limits. `"basis": "interval"` asks that the whole confidence
interval keeps the limit, which few samples rarely allow. `invalid_share` (0
unless you say more) limits runs without a result.

With `levels` in the evaluation every trial runs under several conditions
(darker, blurred, shifted). `over` says what counts: the `first` condition, one
`level`, the `worst`, the `mean` with `weights`, or the `spread`. A changed
picture is a picture computed darker, not your factory with less light.

## Searches

| Strategy | For |
|---|---|
| `openvision.search.bayesian` | the usual choice: trials are expensive and parameters up to about ten |
| `openvision.search.evolution` | several objectives and hundreds of trials |
| `openvision.search.local` | fine tuning from settings that work |
| `openvision.search.grid` | few values each; complete and easy to explain |
| `openvision.search.random` | what the others have to beat |

`ov optimize strategies` lists them with parameters and limits, and those of
extensions. Same seed and same data give the same trials, also after an
interruption, unless time is an objective.

## What a result says

The best of many trials on the same samples is partly the luckiest. `analyze`
says so, with the number of independent samples, trials it cannot tell apart,
candidates at the end of a range, and whether the best is shown to be better
than the settings there are. It chooses nothing.

Samples of a locked partition are refused for a search, whoever asks. The final
test (`evaluate`) is for a trial you chose. Its record says how many samples
the search had seen. If you search on after it, that is recorded, and the
result is no longer independent.

## Files

`optimizations/o0001/` in the dataset: `optimization.json` (what was asked; it
never changes), `workflow.json`, `state.json` (budget added, choices, final
evaluations), and per trial `trials/0001/trial.json` beside its study. Failed,
rejected and timed-out trials stay, with their reason.

## Limits

- A trial that takes too long is stopped between nodes, not inside one.
- A node that acts on something outside makes its trials fail on purpose.
- Extensions compiled in contribute strategies and metrics
  ([extension-sdk.md](extension-sdk.md)); loading them at run time is planned
  for M11.
