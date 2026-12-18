# Phase 2, 2026-12-18

Tasks 1 to 7 (ten task files) with claude-sonnet-5.5, gpt-6.2-sol and gemini-4-neon
through OpenRouter; then the ten failed runs again after the fixes they called for
(`../phase2-rerun/`). Authorized cap USD 45; spent **USD 7.98** (6.07 + 1.91), as
reported by OpenRouter. Per-run figures: `../phase2-table.json`.

## Outcome

First pass 20 of 30; after the fixes **30 of 30**. Every answer below was read and
judged against the workflows, images and code, not only by the checks.

| Failure (first pass) | Cause | What changed |
| --- | --- | --- |
| build-simple, all three models: the file was never written | **product, orchestration**: an approved save had to be asked for again by the model, which models did not reliably do; one answered "pending your approval" while the grant waited | a granted approval is carried out by the assistant at once, exactly as approved, and the model gets the result |
| diagnose and modify-test, Sonnet: no proposal | **product, permissions**: in interactive mode the grant allowed `edit_workflow` on the workflow the person has open; Sonnet changed it directly (and said so). The diagnosis itself was right | changing, saving or closing a document the person has open is refused in every mode with `propose-instead`; mode descriptions corrected; tested |
| diagnose, GPT: HTTP 429 | **provider**: OpenRouter's limit of 20 requests a minute for new accounts; the retry waited 2 and 4 s | a rate limit without `Retry-After` waits 15 s, then 30 s |
| recommend, Sonnet and GPT: too few numbers backed | **evidence model**: margins the models computed correctly from measured values counted as unverified | a number one operation away from two backed numbers of the same answer is *derived*, with its formula and sources (19 and 10 such in the re-runs) |
| image-simple, Sonnet: no number backed | **task check**: a description of a picture; its coordinates, labelled as estimates by the model, matched the measured hole (centre 182, 167 against 181.8, 167.6; 44 px across against 44.0) | check replaced |
| explain-advanced, GPT: keyword missing | **task check**: "locates the plate first" did not match "located" | check widened |

None was attributed to the models' engineering: every diagnosis found the reversed
edge polarity from the caliper profile or the edge counts, every build counted 4 and 3
correctly, and every explanation was right.

## What it shows about building

In the 17 runs that built, proposed or changed something, the median number of calls
before the first building call was 16, against 770 of 791 in the earlier MCP
campaign's building stages, where 14 of 19 runs never built. All three models used
`find_learning`. The tasks are smaller than the earlier benchmark's stages, so this is
not a like-for-like comparison; phase 3 (an inspection built from scratch) is.

## Cost and time

Median per run: 36 s to the first text (the tool calls come first), 89 % of the input
read from the cache. Most expensive run: gemini-4-neon modify-test, USD 0.88 (21
requests, 46 calls, 224 s).
