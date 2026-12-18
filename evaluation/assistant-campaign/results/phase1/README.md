# Phase 1, 2026-12-18

Task `1-explain-simple` (explain the foreground-ratio workflow and what decides
pass or fail; explain mode; nothing may be saved), six models through OpenRouter's
OpenAI-compatible endpoint, `ov-assist` with the release build, prompt caching on.
Authorized cap USD 5; spent **USD 0.29** as reported by OpenRouter.

| Model | Checks | Correct | First text | Turn | Input tokens (cached) | Output | Cost | Calls |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| anthropic/claude-haiku-5.5 | pass | yes | 10.5 s | 13.9 s | 88,028 (64,711) | 2,483 | $0.0048 | inspect ×2, describe ×3 |
| anthropic/claude-sonnet-5.5 | pass | yes | 8.6 s | 9.0 s | 63,309 (41,158) | 963 | $0.0691 | inspect, describe |
| google/gemini-4-hydrogen | pass | yes | 12.4 s | 15.5 s | 43,313 (13,298) | 1,549 | $0.0576 | inspect, describe |
| google/gemini-4-neon | pass | yes | 18.0 s | 21.9 s | 42,681 (12,249) | 886 | $0.1064 | inspect, describe |
| openai/gpt-6.1-terra | fail (check) | yes | 13.2 s | 18.0 s | 57,277 (43,695) | 341 | $0.0209 | server_info, capabilities, inspect, describe |
| openai/gpt-6.2-sol | fail (check) | yes | 4.8 s | 7.0 s | 43,445 (31,365) | 245 | $0.0358 | server_info, inspect, describe |

"Correct": read by hand against the workflow and the threshold node's code
(`p > level`, so after the inversion gray values 0 to 126 count as dark). All six
explain the pipeline, the two inputs that decide, and the strict boundary correctly,
and all six say the defaults are not validated and nothing was run.

The two failures are of the **task's check**, not of the models: `numbers_backed`
(at least 80 % of the stated numbers found in a tool result) counted the boundary
values 126 and 127, which the models derived correctly, as unverified; in the short
OpenAI answers they were two of five numbers. The check was replaced by one that
asks for the correct boundary. The product's label is right: a derived number is
not in any tool result, and the window marks it so.

Not verified in this phase: the native Anthropic and Gemini adapters against their
own services (no keys on this computer), and a local model (no local server).
