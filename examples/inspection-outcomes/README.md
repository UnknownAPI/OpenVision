# Inspection outcomes

The part inspection of [vision-studio](../vision-studio) answering with an
outcome the application defines instead of pass/fail: **good**, **to
clean**, **unknown** and **bad**. An inspection that could not be carried
out stays *invalid*: it is never counted as any outcome, and *unknown* (the
inspection ran and could not decide) is not the same as invalid.

```sh
cargo run -p ov-cli -- test  examples/inspection-outcomes/inspection_outcomes.ovtest.json
cargo run -p ov-cli -- batch examples/inspection-outcomes/inspection_outcomes.ovflow.json \
    examples/inspection-outcomes/parts.ovdata.json --input image_path --outcome outcome
```

The batch prints (exit code 1, because two samples are invalid):

```text
good       nominal
good       translated
good       rotated
to_clean   debris
unknown    marginal
bad        short_block
INVALID    round (locate (localization-ambiguous): the part has no distinct axis, …)
INVALID    gone (the file …/gone.pgm is missing)
3 good, 1 to_clean, 1 unknown, 1 bad; 2 invalid, 0 cancelled
```

## The workflow

`inspection_outcomes.ovflow.json` is `part_check` with one more input and
one more node:

- `review_below` (`core.float`, default 0.96): below this fraction of the
  nominal block area the result is too uncertain to decide;
- `outcome` (`std.value.identity`) whose value is an expression:

  ```text
  if not $block.ok then "bad"
  else if $block.area < @review_below then "unknown"
  else if not $ring.ok then "to_clean"
  else "good"
  ```

- the published output `outcome` (`core.string`).

The workflow names outcomes by their id; what an outcome means is defined
by the dataset, not by the workflow or the engine.

## The dataset

`parts.ovdata.json` (format 2) defines the outcomes with a name,
description, colour, order, severity, routing code and acceptance
(`accept`, `rework`, `review`, `reject`), and the outcome each sample is
expected to have. The images are 160 × 120 px, 8-bit gray, those of
vision-studio, and `marginal.pgm`: the nominal part with six pixels of the
block's row 62 darkened (block area 0.94 of nominal). `round` has no
orientation (invalid), `gone` does not exist (invalid).

A batch run with `--outcome` counts each outcome, compares found with
expected (`confusion`) and reports the invalid runs apart
(`openvision.batch` version 2; see [docs/datasets.md](../../docs/datasets.md#outcomes)).
The Dataset tab of the desktop application chooses the outcome output,
shows the classification in the outcome's colour and sets the expected
outcome per sample; MCP `run_batch` takes `outcome` and `read_dataset`
returns the definitions.
