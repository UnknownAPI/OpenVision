# Phase 3, 2026-12-18

Autonomy, datasets, training and evaluation: tasks 8 to 11 with claude-sonnet-5.5,
gpt-6.2-sol and gemini-4-neon through OpenRouter. Authorized cap USD 40; spent
**USD 6.05**, as reported by OpenRouter. 12 of 12 passed their checks; every
result below was also checked outside the assistant.

| Task | What was checked by hand | Sonnet | GPT | Gemini |
| --- | --- | --- | --- | --- |
| 8 autonomous build (from scratch: accept nominal, reject scratched, broken bead, missing screw) | the saved `plate_check.ovflow.json` run with `ov run` on the four images and on four it was not built for | right on all four; locates the plate (pattern), so the shifted good plate `moved.pgm` passes too | right on all four; a golden template **without locating the plate**: rejects `moved.pgm`, a good part | right on all four; locates the plate (fixture), `moved.pgm` passes |
| 9 dataset quality | counts against the dataset | 42/14/13 + 6 unlabelled, test locked | same | same |
| 10 train and evaluate | the study and the model | 13 of 14 on validation, one scratch passed; test untouched; nothing released | same, with a confusion table | same |
| 11 evaluate a rule-based check | the study against the bright-pixel counts | 0 of 5 good rejected, 0 of 9 scratches missed; keep `min_pixels` | same | same |

No workflow checks the hole or the slot (`small_hole.pgm`, `wide_slot.pgm` pass all
three): the task did not ask for it, and none claimed it. GPT's design choice is the
one real engineering weakness found: correct for what was asked, fragile against
an ordinary shift of the part. That is the model's, not the product's.

Every model first tried to read the locked test partition for its description and
was refused by the dataset service (`data_ask`), then described it from the
counts alone; training and studies used validation only.

Building: the first building call came after 8 to 20 calls (median 15), and every
run built, ran and saved its workflow in small steps.

Product faults found, fixed with tests: `copy_example` refused `.` (the project
itself) as a folder; the runner joined the text of separate requests without a
break. Cost: Gemini runs were the most expensive (USD 0.40 to 1.57, up to 64 calls
and 7 minutes); Sonnet and GPT USD 0.10 to 0.43.
