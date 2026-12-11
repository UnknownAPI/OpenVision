# Independent verification of 1d5e947 (D6 outcome agreement, G8 batch overrides)

Release build of `1d5e947` with OpenCV and ONNX Runtime, in a separate
detached worktree. `openvision.batch` is now schema version 3.

## D6: agreement in outcome batches

The expected values were computed independently from the per-sample
outcomes of the original baseline batch
([../../results/batch-hybrid-pcb1-quick.json](../../results/batch-hybrid-pcb1-quick.json)).
The computation applied the acceptance of each outcome in
[datasets/outcomes.json](../../../datasets/outcomes.json): good → accept,
bad → reject, manual_review → review, unknown → undecided, to_clean →
rework.

| Hybrid, pcb1 quick (20) | dbd3060 | expected (independent) | 1d5e947 `ov batch` | 1d5e947 MCP `run_batch` |
| --- | --- | --- | --- | --- |
| by outcome | bad 12, good 3, manual_review 3, unknown 2 | — | same | same |
| by expected: good | — | good 3, manual_review 3, unknown 2, bad 2 | same | same |
| by expected: defective | — | bad 10 | same | same |
| agreement: good accepted / rejected | 0 / 0 | 3 / 2 | 3 / 2 | 3 / 2 |
| agreement: defective accepted / rejected | 0 / 0 | 0 / 10 | 0 / 10 | 0 / 10 |

Review and undecided outcomes (manual_review, unknown) are reported in
`by_expected` and stay out of the agreement, as the directive asks. Files:
[batch-hybrid-pcb1-quick.json](batch-hybrid-pcb1-quick.json),
[batch-mcp.json](batch-mcp.json).

## G8: input overrides for a batch

The strongest check is a reproduction. The original held-out surface
evaluation of macaroni1 ran `ov run` once per image with the tuned settings
(tolerance 20, edge_margin 12, reject_area 100, review_area 60). The same
100 images were now run as one `ov batch` with those settings as `-i`
overrides ([batch-surface-macaroni1-evaluation-overrides.json](batch-surface-macaroni1-evaluation-overrides.json)):

- **100 of 100 samples** have the same outcome as the per-image runs.
- The report repeats the effective overrides in `inputs`.
- The same four overrides through MCP `run_batch` `inputs` on the quick
  profile give exactly the CLI's `by_expected` and agreement. Without them
  (the workflow defaults) the result is visibly different: good accepted
  0 of 10 instead of 6 of 10.
- An override of the sample input is refused. The CLI exits with code 2
  and `invalid-input`; MCP returns `run-input`. The message is the same in
  both: "a batch gives this input each sample's path; it cannot be
  overridden".

The showcase's evaluations can therefore use `ov batch` from this build on.
The original results are left as they were (per-image `ov run`).

## Observations

1. **Refusal codes differ:** the same refusal is `invalid-input` in the
   CLI and `run-input` over MCP. CLAUDE.md asks for stable codes shared by
   people, programs and agents.
2. **`counts.accepted` and `counts.rejected` stay 0 in outcome mode,**
   while `agreement` carries the acceptance. A reader of `counts` alone
   still sees "accepted 0". Either fill them from the acceptance or
   document that they belong to verdict mode only.
3. The exit code is 1 for both batches (good boards rejected), which
   follows the documented contract (carried out, answer no).

Not checked here: the desktop Dataset tab's display of `by_expected`, and
`-s` (configuration variables) overrides; the showcase workflows have no
variables that a batch would set.
