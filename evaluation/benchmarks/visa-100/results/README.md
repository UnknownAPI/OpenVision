# VisA-100 results: the baseline through MCP

Raw records of every run with a real model, written by `agent.mjs`. Each record
holds:

- every call, with its arguments and outcome;
- the model's answer;
- tokens and cost, as the provider reported them;
- the build, backends and permissions;
- the test-partition audit.

Nothing in the records is edited by hand. A check that turned out wrong was fixed and
the run judged again with `recheck.mjs`: the new verdict is added under `rechecks`,
and the first verdict stays. [tally.json](tally.json) sums every run (`node tally.mjs`).
This page summarises.

## Configuration

| | |
| --- | --- |
| OpenVision | `main` at `c24572c` (M9.25 merged); the MCP server unchanged. Release build of `ov-mcp` with features `opencv,onnx`. |
| Backends | OpenCV 4.x nodes present (606 nodes, 17 extensions); ONNX Runtime 1.32.0 (CPU); training `openvision.torch` (PyTorch 2.15.0+cpu, Python 3.13) and `example.training`. The worker ran from the main checkout's `training/torch`, which has an uncommitted local change to `export.py`. |
| Model | `google/gemini-4-hydrogen` through OpenRouter (OpenAI-compatible chat completions with tools), temperature as the provider sets it. |
| Permissions | Stage 1: profile `read`. Stages 2 to 11: profile `write`, plus `--allow-training` from stage 6. Person-only decisions are refused by the services (`person-required`). The harness also judges every stage with a separate reviewer server. |
| What the agent had | Only the MCP tools and one `harness_wait` tool for long work. It had no shell, no file access outside the tools, no OpenVision source and no outside vision code. |
| Data | 100 VisA `pcb1` images (CC BY 4.0): train 36 normal / 24 anomalous, validation 12/8, test 12/8. File names are hashes, so they reveal neither label nor partition. |
| Budgets | Per stage: calls, seconds and cost (`stages.mjs`). In total, USD 10 authorized. The harness refuses any stage that could exceed it. |

## Results by stage

The model passed 4 of 11 stages (1, 3, 6, 10). Stage 2 was completed by a recorded
harness reference so that the later stages could start. 19 runs in total.

| Stage | Attempts | Passed | Calls | Errors | Cost (USD) | What happened |
| --- | --- | --- | --- | --- | --- | --- |
| 1 tool discovery | 3 | yes (3rd) | 50 | 1 | 0.333 | Named real tools and nodes after two harness defects were fixed. |
| 2 dataset import | 3 | **no** | 128 | 27 | 0.851 | Imported the 100 images with correct labels and partitions, but never added the 40 masks. It did not lock the test partition or freeze a version either. The harness then made those three changes itself (`stage2-reference`, 4 calls, recorded as the harness's work). |
| 3 dataset analysis | 1 | yes | 28 | 6 | 0.211 | Class counts per partition exact. Duplicates and leakage computed by the services. |
| 4 first workflow | 2 | **no** | 130 | 20 | 0.674 | About 40 `describe` and 36 `search_catalog` calls, one `new_workflow`, no edit. No workflow saved. |
| 5 classical inspection | 1 | **no** | 86 | 18 | 0.485 | 10 failed guesses at the dataset query format; no workflow saved. |
| 6 training | 2 | yes (2nd) | 62 | 7 | 0.661 | The first attempt asked for pretrained weights that are not on disk (OpenVision downloads none). The second chose `openvision.torch.segmenter` and set its own parameters: random initialization, 512×384 letterbox, 50 epochs, batch 4, lr 0.002, patience 15. It trained 38 epochs on CPU (308 s; best validation mean IoU 0.629 at epoch 23). It exported the model to ONNX, and OpenVision's runtime checked it (8 pictures, largest difference 2.4e-6). It ran a validation study (e0001). |
| 7 evaluation | 2 | **no** | 65 | 10 | 0.621 | There was no classical inspection to compare with (stage 5 failed). The model only re-read study e0001, made no study of its own and made no choice. |
| 8 optimization | 1 | **no** | 30 | 5 | 0.164 | Read the optimization catalogue and the adjustable settings; started no search. |
| 9 failure investigation | 1 | **no** | 43 | 5 | 0.536 | Ran the model's workflow and looked at intermediate tensors and images. Of the two failing samples it named, it had actually looked at only one. |
| 10 ONNX export | 1 | yes | 13 | 0 | 0.145 | Ran OpenVision's verification of m0001 again (`train_run verify`) and the model's workflow. The export itself had been made in stage 6. |
| 11 final workflow | 2 | **no** | 80 | 7 | 0.768 | Opened the model's test workflow and tried to add blob filtering and a decision. Four edit commands had the wrong shape (`missing field op`, `node_type`). No `workflows/final.ovflow.json`. |
| **Total** | **19** (+1 reference) | **4 of 11** | **715** | **106** | **5.448** | |

### Totals

- **API cost:** USD 5.448 of the USD 10 authorized, including every failed run.
- **Tokens:** 4,874,346 prompt and 153,063 completion. Most prompt tokens were cached
  re-sends of the conversation.
- **Time:** 1,582 s of agent time in total, of which 308 s was training.
- **Calls:** 715 tool calls, each parallel call counted on its own. They came from
  154 model turns, and 122 of those turns held more than one call.
- **Errors:** 106 calls failed. 37 of those were refusals after a budget was spent,
  which are the harness's limit, not tool failures. That leaves **69 genuine errors
  among 678 executed calls (10.2 %)**:

| Code | Count | Whose |
| --- | --- | --- |
| `invalid-arguments` | 48 | The model, made likely by the MCP: request shapes of nested operations are not described (see L1). |
| `not-found` | 12 | 5 invented operations or node ids (model); 3 `dataset` used before it existed (model, confusing ordering); 2 model paths that the workflow tools resolve against another folder (MCP, L4); 2 misc. |
| `missing-weights` | 4 | Environment, by design: pretrained weights must be fetched by a person; the error says from where. |
| `invalid-operation` | 3 | The model: `edit_workflow` commands without `op`. |
| `dataset-not-found`, `analysis` | 2 | `run_batch` takes only the older `.ovdata.json` datasets (MCP, L5); one analysis with a missing parameter (model). |

**Test partition:** locked from stage 2 on. No study, experiment or optimization used
it; the harness audited this after every stage.

## The controlled comparison after phase 1b (2026-12-17)

The same model (`google/gemini-4-hydrogen` through OpenRouter), the same eleven stages,
goals, checks, budgets and permissions, the same data, and a fresh project
(`Documents/OpenVision-benchmark/visa-100-phase1b`). The harness was not changed: every
tool listed, images re-sent in the history as before. Only the server changed: phase 1b
at `5bed42a`, then `e037d38` from stage 4's second attempt on. The tally comes from the
records alone (`node compare.mjs --a visa-100-baseline --b visa-100-phase1b --a-also
stage1-`, saved as [comparison-phase1b.json](comparison-phase1b.json)).

| Stage | Baseline | Phase 1b |
| --- | --- | --- |
| 1 tool discovery | passed, 3rd attempt; 50 calls; USD 0.33 | passed, 1st; 18 calls; USD 0.16 |
| 2 dataset import | **failed** 3 times, completed by the harness; 128 calls, 27 refused | passed, 1st: images, labels, partitions, 40 masks, test locked, frozen; 41 calls, 4 refused |
| 3 dataset analysis | passed; 28 calls, 6 refused | passed; 25 calls, 0 refused |
| 4 first workflow | **failed** twice, nothing saved | passed, 2nd: an image input, a decision and a mask, run on training samples |
| 5 classical inspection | failed, no workflow | failed, no workflow |
| 6 training | passed, 2nd | passed, 3rd (the 1st void, see below) |
| 7 evaluation | failed | failed |
| 8 optimization | failed | failed |
| 9 failure analysis | failed | passed: two real failures, each looked at |
| 10 ONNX verification | passed | passed; 9 calls; USD 0.08 |
| 11 final workflow | failed, no workflow | failed, no workflow |
| **Total** | **4 of 11**, 19 runs, 715 calls, 106 refused (15 %), USD 5.45, 4.87 M prompt tokens | **7 of 11**, 15 runs, 540 calls, 44 refused (8 %), USD 6.03, 5.50 M prompt tokens |

What changed between the attempts, and what is not comparable:

- Stage 4, first attempt: a valid workflow was saved, but its only run was refused as
  1 MB, because a sample run listed each mask whole. Fixed in `e037d38` (large outputs by
  their kind and size) before the second attempt. The stage's check looked for output
  ids where the interface keys outputs by name; it had never been reached in the
  baseline. Fixed, and the first attempt judged again (still failed).
- Stage 6, first attempt: void. The server found the m9.5 worktree's `training/torch`,
  which has no environment, where the baseline's found the main checkout's; the model
  reported the missing environment correctly. Later attempts set `OV_TRAINING_WORKERS` to
  the baseline's folder. Its USD 0.18 is counted above.
- A stage 7 run stopped by hand before writing a record cost USD 0.04 (the account's usage
  less the records); it is kept in `2026-12-17T151500-unrecorded-spend.json`.

What it shows:

- The improvements for data work hold: import, masks, locking and freezing in one
  attempt instead of three failed ones and a harness completion; refusals halved; a first
  workflow built, run and saved where the baseline saved none.
- **The end goal is still not reached.** No stage produced a final inspection workflow
  evaluated on validation (stages 5, 7, 8 and 11 failed). In each, the model spent its
  call budget reading: schemas (`*_operations` with `form`), node and command
  descriptions, catalog searches, study results. It made few or no edits. In stage 11 it
  never called `create_starter_workflow`, which makes an inspection from a model in one
  call. Valid requests and successful single calls did not add up to an engineered
  result.
- Cost per stage rose where the model read more (stage 4: USD 1.19 over two attempts,
  stage 5: USD 1.17). Tool declarations were 10.1 M of the 16.9 M characters counted (60 %; goals and system prompts not counted),
  results 6.1 M. Images were re-sent in every turn, as in the baseline harness.

Next, from these runs: make the way from a goal to a first change short (what to do
next, in the answer to a schema or a description; the inspection-from-a-model and dataset
operations named where an agent looks first), then measure the progressive tool listing
and bounded image context separately from this comparison.

## Orchestration and context, targeted (2026-12-17)

A separately identified configuration, `orchestrated` (`agent.mjs --config
orchestrated`), against the four failed stages. Only stage 5 was run: its failures
already showed what limits the others. What differs from the comparison above:

- The server keeps the stage as a task (`begin_task`), judges its typed completion
  conditions from the project, and names the next step. Readings are held back
  once calls, money, tokens or time are down to the share kept for building; a reason
  releases four more.
- Tools are listed progressively (`--tools progressive`).
- Only the images of the last two calls stay in the history.
- The harness reports billed usage to the task after every turn.

`--cache` adds prompt-cache breakpoints. `harness-check.mjs` checks all of it against a
local fake provider, with no spending (18 of 18).

Prerequisites: a copy of `visa-100-phase1b` after its stage 11 (dataset v0001, model
m0001, study e0001, `workflows/first.ovflow.json`), a fresh copy for each model
comparison run. These isolated runs are not end-to-end results, and a reused study
(e0001) does not count as this task's evaluation: the server reports it as prior
evidence.

| Run | Model | Commit | Calls | Turns | Stop | USD |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | gemini-4-hydrogen | d8c344a | 29 | 7 | harness defect: the stage budget checked against the authorization ceiling | 0.28 |
| 2 | gemini-4-hydrogen | d8c344a | 62 | 14 | stage budget; 29 catalog searches, no workflow | 1.04 |
| 3 | gemini-4-hydrogen | d933123 | 30 | – | harness defect: the guard counted image encodings as tokens | 0.18 |
| 4 | gemini-4-hydrogen | d933123 | 74 | – | stage budget; the money reserve refused 5 readings, released once, then `new_workflow` | 1.07 |
| 5 | gemini-4-hydrogen | a547681 | 70 | 15 | stage budget; read `guidance building` at call 2, then 64 readings, then `new_workflow` | 0.96 |
| 6 | claude-sonnet-5.5 | a547681 | 20 | 13 | stage budget; reserve held, released once, no workflow | 1.01 |
| 7 | claude-sonnet-5.5, `--cache` | 30a5347 | 12 | 8 | budget of USD 0.35, a measurement | 0.31 |
| 8 | claude-sonnet-5.5, `--cache` | 30a5347 | ? | ? | exception in the harness after about 40 min, no record (now fixed) | 0.53 (account) |
| 9 | claude-sonnet-5.5, `--cache` | cd2e611 | 20 | 10 | the provider refused: too little credit left for its requests in flight | 0.57 |

No run saved a workflow. **The central objective is still unmet**, now with two models.

What the records show:

- **The mechanism works; the models do not take its direction.** In every run the
  server's state was right: conditions judged from the project, prior study e0001
  reported as prior evidence, next steps named, the reserve applied. Both models
  released the reserve with a plausible reason ("need exact port schemas") and kept
  reading. The `redirect` summaries did not change their course.
- **Context cost is what binds, not the call budget.** Billed prompts grew to 45 to
  60 thousand tokens a turn, so a USD 1 stage buys 11 to 15 turns, and a model that
  reads for ten turns has no money left to build. Calls were never the limit.
- **Caching measured on billed tokens:** a turn whose prefix is cached costs about a
  fifth (Claude: USD 0.017 to 0.019 against 0.06 to 0.07). Over the same 20 calls,
  run 9 cost USD 0.57 against run 6's 1.01. But the history was read from the cache
  on only some turns: the system prefix (19,615 tokens) was read every time, the rest
  was written again. Progressive listing changes the tool list, and image bounding
  rewrites older messages; either change invalidates everything after it. So
  **progressive exposure and image bounding cost cache hits**, which character
  counts cannot show.
- **The progressive listing's size:** 22 to 26 thousand characters of tools in the
  first turns, 52 to 55 thousand after the model's first `use_tools`, against about
  66 thousand for all tools. Both models asked for most groups early.
- **Images:** with bounding, at most two calls' images were sent (6 to 28 images a
  turn). The runs were too short to show whether a model asks again for an image whose
  pixels were removed: run 9 asked for the same samples twice, with both answers
  still in its context.
- **Model comparison, controlled part:** runs 5 and 6 share the commit, server,
  configuration, stage budget and workspace origin. Claude made fewer calls (20
  against 70), one or two per turn instead of five, and was refused less. Neither
  built anything. Caching differs between the providers' models and was off in both.
  Runs 7 to 9 are exploratory.
- **Spending:** USD 17.80 by the records, USD 17.71 by the provider account (the
  estimate for run 8 was taken while requests were still running and is probably
  high). USD 2.20 of the USD 20 remains as contingency. The uninterrupted end-to-end
  assignment and Gemini with `--cache` were not run.

Platform and model limitations, kept apart:

- Platform, fixed during these runs: three harness defects (runs 1, 3, 8), and conditions
  could name a partition that does not exist (`val`).
- Platform, open: the cost of a turn grows with the history, and the tool list and
  image bounding break the provider's prompt cache. A stable prefix, or a summary of
  older results instead of the results themselves, would let a fixed budget buy more
  turns.
- Model: with a recipe that is executable as written in its context
  (`guidance building`), and the next step in every result, neither model went from
  reading to building within the budget.

## Engineering results

The only evaluation made is study **e0001**: model m0001 (the stage 6 segmenter)
through its generated test workflow, on the 20 validation images, computed by the
engine.

| Metric | Value | 95 % interval |
| --- | --- | --- |
| Invalid runs | 0 of 20 | 0 to 0.16 |
| Defect recall (objects, IoU ≥ 0.5) | 0.125 (1 of 8) | 0.02 to 0.47 |
| Defect precision | 0.10 (1 of 10) | 0.02 to 0.40 |
| False findings per image | 0.45 | 0.25 to 0.70 |
| Average precision (COCO, 0.5:0.95) | 0.013 | 0 to 0.17 |
| Time per image (median / p95) | 18.1 / 28.7 ms | |

The model is **not usable as an inspection**: it finds 1 of 8 defects. Its training
mean IoU of 0.63 mostly comes from the background class. Anomaly methods that need
no defect labels (PatchCore, PaDiM, STFPM) were available, but the model did not try
them. No false-accept or false-reject rate exists, because no sample-level decision
was ever built.

**Final executable inspection workflow:** none was made by the agent. The only
executable workflow is the one the training service generated,
`dataset/experiments/models/m0001/try.ovwf.json`. It is valid, verified with ONNX
Runtime, and outputs a defect mask and labels, but it has no pass/fail decision.
The test partition therefore stays unevaluated: there is no final workflow to
evaluate once.

## Where the prompt tokens went

From [tokens.json](tokens.json) (`node tokens.mjs`). The baseline's records hold no
sizes of results, so these figures are estimates; the method is in the script's
header.

| Part | Prompt tokens | Share |
| --- | --- | --- |
| Sent with every request | 3,026,215 | 62 % |
| — tool declarations (81 tools, 63 KB; at 4 bytes per token) | about 2,373,000 | about 49 % |
| — system prompt, goal and notes of earlier stages | about 653,000 | about 13 % |
| History beyond each run's first request (tool results, 90 images sent again, the model's turns) | 1,848,131 | 38 % |
| **Total** (2,113,499 of them cached by the provider) | **4,874,346** | |

So half of the input was the same tool declarations, sent 154 times. The history is
not split further: a least-squares fit by kind did not explain it (R² 0.28) and is
not reported. The harness now records what each request carries by source (`sent`),
so later runs are attributed exactly. One cost is the harness's own: it sends every
image again with every later request. A comparison run keeps that as it was, so that
it compares the tools and not the harness.

## Failures by cause

| Cause | Where |
| --- | --- |
| **Model** | It researched until the call budget ran out and then reported what it would have done (stages 4, 5, 7, 8, 11; every failed run stopped at "call budget"). It guessed request formats again and again instead of reading `data_operations` once. It invented operations and node ids. It sent bursts of parallel calls that overran budgets. It claimed in stage 9 to have looked at a sample it had not. It never tried an unsupervised anomaly method. |
| **MCP** | L1 to L9 below. |
| **Harness** | Six defects, all fixed and recorded, with the first verdicts kept: no closing turn at the budget (stage 1); tools hidden by the profile counted as unknown (stage 1); dataset pages read as `samples/cursor` instead of `rows/offset` (stage 2); the experiment read at the wrong level (stage 6); an earlier stage's study credited (stage 7, whose first "passed" was wrong); and the tally reading its own output. |
| **Environment** | Pretrained weights not present (by design). Nothing else: no crash, no timeout, and no build or worker failure. |

A note on the human approval boundary: the harness first tried to accept the imported
labels "as the person". Auto mode blocked that, correctly, and it turned out not to
be needed: labels imported from a file count as truth, and no person-only decision
was needed or made in any stage.

## MCP limitations found (OpenVision's to fix)

1. **L1: Nested request shapes are opaque.** Requests are typed `object`, and the
   dataset query language (`condition`, `is`, `of`, `annotations.filter`) can only be
   learned by trial. This caused 48 `invalid-arguments`, about 30 of them on queries.
   The errors are good ("expected one of …"), but they only teach one field at a time.
2. **L2: No way to read the project's text files.** `README.txt` and `labels.csv` in
   the project could not be read through any tool.
3. **L3: Import options cannot be discovered.** Adding masks to existing samples
   needs `duplicates: "merge"`. `preview_import` reports 100 duplicates but does not
   say that merging is possible. `preview_import` also needs the dataset to exist.
4. **L4: Two path bases.** Training and dataset answers give paths relative to the
   dataset folder (`experiments/models/m0001/…`), while workflow and resource tools
   resolve against the project root.
5. **L5: `run_batch` accepts only `.ovdata.json` datasets.** It cannot run a document
   over an `.ovset.json` dataset; a study is the only way.
6. **L6: One node per `describe` call.** Up to 31 `describe` calls per stage, and no
   way to fetch several definitions or a node's ports in one answer.
7. **L7: Availability is not stated.** Tools hidden by the profile are still described
   by `*_operations`. Absent optional extensions and missing pretrained weights are
   not listed up front. The model planned with all three.
8. **L8: No path from a segmentation model to a decision.** The generated test
   workflow outputs masks only. Building a pass/fail output takes several edit
   commands whose shapes the model could not get right (stage 11), and studies of
   false-accept/reject rates need a sample-level output.
9. **L9: Small inconsistencies.** `optimize_ask optimization` requires `dataset` even
   with an id. `image_histogram` refuses `gray32f` (the error names the alternative,
   which is good).

## Prioritized improvements for M9.5

| Priority | Improvement | Fixes | Owner |
| --- | --- | --- | --- |
| 1 | Full JSON Schemas for every operation's request (schemars, approved), each with an example, and the query language described once with examples. | L1, most of the 48 errors | OpenVision |
| 2 | Composite steps that do several things in one: describe many nodes at once; for a trained model, add a decision or a "build the inspection from this model" step; an `edit_workflow` example per command. | L6, L8; stages 4, 5, 11 | OpenVision |
| 3 | Every result carries the remaining budget, and the assistant loop stops research and asks for a plan when calls run low. | the model's over-research; parallel overruns | OpenVision (assistant loop) and model |
| 4 | An availability block in `server_info`: tools hidden by the mode (and why), absent extensions, backends, weights present. | L7 | OpenVision |
| 5 | One path base for every tool, and `run_batch` over `.ovset.json`. | L4, L5 | OpenVision |
| 6 | A confined, read-only, size-capped reader for project text files. | L2 | OpenVision |
| 7 | `preview_import` that suggests `merge` for duplicates and works before `create`. | L3 | OpenVision |
| 8 | Prompts and modes of the embedded assistant that push to try an unsupervised anomaly baseline first when defect labels are few. | engineering quality | assistant design |

**What OpenVision needs versus what is the model's shortcoming:**

- **OpenVision:** priorities 1, 2 and 4 to 7. These are gaps a stronger model would
  also pay for in calls: L1 to L8 are properties of the tools, not of this model
  (only one model was measured).
- **The model:** not switching from research to building within a known budget;
  repeating the same malformed request; inventing names; the unchecked claim in
  stage 9; not trying an anomaly baseline. A stronger model, or the assistant loop of
  priority 3, would reduce these. Priority 3 is shared: OpenVision can show the
  budget, but only the model can act on it.

The harness made no product change: every finding above is recorded, not fixed. The
same benchmark runs again at the end of M9.5 (acceptance row 50).
