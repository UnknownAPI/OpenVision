# VisA-100 results

Raw records of every run with a real model, written by `agent.mjs`: each call with
its arguments and outcome, the model's answer, tokens and cost as the provider
reported them. Nothing here is edited by hand; this page only summarises.

## Baseline through MCP (before the tool layer changes), 2026-12-17

Model `google/gemini-4-hydrogen` through OpenRouter; `ov-mcp` debug build of
`831ccee`/`3838e37` (no OpenCV, no ONNX Runtime), profile `read`.

| Run | Stage | Calls | Errors | Check | Cost (USD) | Note |
| --- | --- | --- | --- | --- | --- | --- |
| 120308 | 1 tool discovery | 15 | 1 | failed: no answer | 0.080 | the harness stopped at the call budget without asking for the answer; fixed: the agent now gets one turn without tools to answer |
| 120336 | 1 tool discovery | 20 | 0 | failed | 0.150 | named one tool that does not exist (`person`) and six OpenCV nodes that exist in OpenVision but not in this build; the check also counted tools hidden by the `read` profile as unknown, which was wrong and is fixed (a tool for a later step exists even if this profile cannot call it) |
| 120438 | 1 tool discovery | 15 | 0 | **passed** | 0.103 | 16 tools and the node ids named all exist |

Total spent so far: USD 0.33. Stages 2 to 11 are not written yet.

## Friction found so far

1. **Tools hidden by the profile are still named.** The `*_operations` answers
   describe operations of tools that the `read` profile does not list; a model plans
   with them. Either list them as unavailable, or say which tool and profile an
   operation needs (the embedded assistant's modes, ADR 0089, should say why a tool
   is absent).
2. **Nodes of extensions that are not built in.** A model named OpenCV node ids that
   this build does not have; nothing in `server_info` or `catalog_summary` told it
   that OpenCV is an optional build. `catalog_summary` should name the optional
   extensions that are absent.
3. **Parallel calls overrun the call budget.** One turn may hold eight calls; a
   budget is reached mid-turn. The tool layer's budgets (ADR 0089) must count calls
   as they are made, not per turn.
4. **A required argument left out.** One `search_catalog` call had no `kind`, which the
   schema requires; the refusal (`invalid-arguments`) was right. Counted as the agent's
   error, not the tools'.
