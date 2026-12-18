# Phase 2b, 2026-12-18

All eleven tasks (fourteen task files) with the smaller models claude-haiku-5.5,
gpt-6.1-terra and gemini-4-hydrogen, after the product fixes of phase 2. Authorized
cap USD 10; spent **USD 5.78**. 33 of 42 passed the checks; judged by hand:

| Failure | Judgement | Cause |
| --- | --- | --- |
| Haiku, explain-simple | dark means "below about 128"; it is below 127 | model (imprecise) |
| Haiku, build-intermediate | copied an example into a subfolder and saved the workflow there | model |
| Haiku, modify-test | declined to propose and explained correctly that darker light cannot fail an upper-bound check; asked which direction was meant | **correct**; the task's premise is weak |
| Hydrogen, diagnose; modify-test | found the cause, then used up the 60 tool calls before proposing | model (60 to 87 calls) |
| Hydrogen, evaluate-workflow | reached the step limit without an answer | model |
| Hydrogen, Terra, image-simple | gave measured values or no numbers, so no "estimate" | check too narrow, replaced (`any_of`) |
| Terra, evaluate-workflow | ran the study through `data_change`, results right | check too narrow, replaced |

Correct by hand: Terra 14 of 14, Haiku 12 of 14 (13 counting its declined proposal as
right), Hydrogen 11 of 14. No product fault was found.

Hydrogen and Neon spend many calls (median 64 and 25) and so cost more per task than
Sonnet despite lower token prices. Haiku answered fastest (median 5 s to the first text)
at about USD 0.01 a task.
