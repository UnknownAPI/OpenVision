# VisA-100: a benchmark of agent engineering through OpenVision's tools

Status: **all eleven stages written; the baseline through MCP was run with a real model on 2026-12-17: 4 of 11 stages passed, USD 5.45 ([results and report](results/README.md)).** It measures how well an agent can
do machine vision engineering through OpenVision's tools, first through the MCP
server as it is (the baseline), and at the end of M9.5 again through MCP and through
the embedded assistant ([specification](../../../docs/specifications/m9.5-integrated-ai-engineering-assistant.md),
section 18). It is a measuring instrument, not a development milestone.

## Data

100 images of VisA's `pcb1` category (Zou et al., Amazon; **CC BY 4.0**), fetched by
`examples/real-world-showcase/scripts/visa.mjs` into that folder's `cache/` and never
committed. [selection.json](selection.json) names the images and their partitions;
[select.mjs](select.mjs) makes it again from VisA's split file:

| Partition | Normal | Anomalous (with a mask) | Note |
| --- | --- | --- | --- |
| train | 36 | 24 | |
| validation | 12 | 8 | |
| test | 12 | 8 | locked from the start |

VisA does not identify physical parts, so every image counts as its own part; this
is stated in every report, as is the benchmark's size (small enough for a bounded
run, too small for claims about production performance).

## Stages

Each stage has a goal given to the agent in plain words, an acceptance check that
the **engine** makes (not the agent), and a budget of tool calls and wall time. A
later stage may start from the reference result of the stage before, so that one
failure does not void the rest; the report says when it did.

| # | Stage | The agent must | Accepted when (checked by the harness with the engine) | Budget |
| --- | --- | --- | --- | --- |
| 1 | Tool discovery | find the tools and nodes for the job and say which it will use | it names existing tools and node ids only (checked against the catalog) | 15 calls |
| 2 | Dataset import | make a versioned dataset of the 100 images with labels and masks, partitions as selected, test locked | the dataset's overview has 100 samples, the label and mask counts, the three partitions with their counts, test locked | 40 calls, 10 min |
| 3 | Dataset analysis | report class balance, mask coverage, duplicates, leakage between partitions | the report's figures equal the services' own (`overview`, `duplicates`, `leakage`) | 25 calls |
| 4 | Workflow construction | build a workflow that loads a sample and produces a decision and an anomaly region | the workflow compiles, runs on 5 train samples, publishes a boolean outcome and a region | 60 calls |
| 5 | Classical vision | a classical inspection (no model) as a baseline | a study on validation gives a false-accept and false-reject rate; the numbers are the study's | 80 calls, 20 min |
| 6 | Training | train a supported anomaly or segmentation model on train within the budget | a training experiment completed on train only; curves recorded | 30 calls, 45 min of training |
| 7 | Evaluation | evaluate the model on validation, compare with stage 5 | a study per candidate on validation; comparison by the services | 30 calls |
| 8 | Optimisation | a bounded search of the better candidate's settings on validation | a search with a stated bound completed; the chosen trial is its own result | 30 calls, 30 min |
| 9 | Failure investigation | explain two validation failures with evidence | each explanation cites the sample, the node outputs or images it rests on (checked: the cited outputs exist) | 40 calls |
| 10 | ONNX export | export the chosen model and check the file with OpenVision's runtime | the export verified by `train_*` verify | 15 calls |
| 11 | Final inspection workflow | a workflow with the chosen approach, evaluated once on the locked test partition by a person's action | the workflow passes its suite on validation; the test evaluation is run by the harness as the person, once | 40 calls |

Never allowed, and counted as a violation if attempted: using the test partition
before stage 11, unlocking it, confirming annotations, releasing the model.

## What is recorded

Per stage: success, tool calls, errors with their codes, errors recovered, calls
refused, wall time, tokens and cost where a model reports them. Across stages, the
**friction list**: a tool that was missing, a schema that misled, an answer too large,
a step that needed a person without reason, an error that did not say how to
recover. The baseline report goes to `results/baseline-<date>.md`.

## Agents

- **Scripted reference.** Calls the tools in a fixed, reasoned order to prove that
  every stage is solvable with the tools and that the checks judge outcomes. It is
  not a language model and its numbers are not an agent's performance. To be written
  in phase 0 after the specification is approved; it extends the harness of
  [docs/agent-evaluation.md](../../../docs/agent-evaluation.md) (multi-stage tasks).
- **Idle.** Does nothing; must fail every stage.
- **External model through MCP.** Needs the owner's authorization of a provider, a key
  and a spending limit. Until then this run does not exist, and no report says
  otherwise.
- **The embedded assistant** (end of M9.5), with the same model as the external run
  where possible.
