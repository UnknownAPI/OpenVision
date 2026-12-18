#!/usr/bin/env node
// Where the prompt tokens of recorded runs went (spec 18.1, item 8).
//
// Runs recorded with `sent` (what each request carried, by source) are
// attributed from it. The baseline's runs predate that record; for them the
// attribution is an estimate, labelled so:
//   - every request carries the system prompt, the stage's goal and notes,
//     and the tool declarations: the first request of a run measures all of
//     it (its prompt tokens), and the declarations' share of it is computed
//     from their bytes, listed again from the same server build and profile;
//   - what a later request carries beyond the first is history: tool results
//     (the last 8 whole up to 12,000 characters, older ones cut to 1,500),
//     images (sent again with every request) and the model's own turns. It is
//     not split further: a least-squares fit by kind did not explain it
//     (R² 0.28, negative coefficients) and is not reported.
//
//   node tokens.mjs --ov-mcp PATH [--root DIR]
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";
import { STAGES } from "./stages.mjs";

const arg = (n) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : undefined; };
const root = arg("root") ?? process.cwd();
const runs = readdirSync(new URL("./results/", import.meta.url))
  .filter((f) => /-stage\d+-(?!reference)/.test(f) && f.endsWith(".json")).sort()
  .map((f) => ({ file: f, ...JSON.parse(readFileSync(new URL(`./results/${f}`, import.meta.url), "utf8")) }))
  // The first runs of stage 1 predate these fields: their stage's.
  .map((r) => ({ ...r, profile: r.profile ?? STAGES[r.stage].profile ?? "read", training_allowed: r.training_allowed ?? !!STAGES[r.stage].training }));

// The declarations' size per profile, as the harness sends them.
const declarations = {};
for (const r of runs) {
  const key = `${r.profile}${r.training_allowed ? "+training" : ""}`;
  if (declarations[key]) continue;
  const m = await McpClient.start(arg("ov-mcp"), ["--root", root, "--profile", r.profile, ...(r.training_allowed ? ["--allow-training"] : [])]);
  const tools = await m.tools();
  await m.close();
  const functions = tools.map((t) => ({ type: "function", function: { name: t.name, description: t.description ?? "", parameters: t.inputSchema } }));
  declarations[key] = { tools: tools.length, bytes: JSON.stringify(functions).length + 330 };
}

const IMAGE_TOOLS = new Set(["data_image", "get_image", "image_region", "region_preview"]);
const rows = []; // per request: the run, its first prompt, and what history it carried
for (const r of runs) {
  let next = 0, images = 0, results = 0, assistant = 0;
  const first = r.turns[0]?.usage?.prompt_tokens ?? 0;
  r.turns.forEach((t, i) => {
    const p = t.usage?.prompt_tokens ?? 0;
    rows.push({ run: r.file, i, prompt: p, cached: t.usage?.prompt_tokens_details?.cached_tokens ?? 0, first,
      images, recent: Math.min(results, 8), old: Math.max(0, results - 8), assistant });
    const calls = r.calls.slice(next, next + t.tool_calls);
    next += t.tool_calls;
    images += calls.filter((c) => c.ok && IMAGE_TOOLS.has(c.tool)).length;
    results += t.tool_calls;
    assistant += (t.text ?? "").length + 120 * t.tool_calls;
  });
}

const total = rows.reduce((s, x) => s + x.prompt, 0);
const cached = rows.reduce((s, x) => s + x.cached, 0);
const per = (f) => rows.reduce((s, x) => s + f(x), 0);
const bytesPerToken = 4;
const declTokens = per((x) => { const r = runs.find((q) => q.file === x.run); return declarations[`${r.profile}${r.training_allowed ? "+training" : ""}`].bytes / bytesPerToken; });
const fixed = per((x) => x.first);
const imagesSent = per((x) => x.images);
const out = { method: "estimate for runs without `sent` (see the header of tokens.mjs)", runs: runs.length, requests: rows.length,
  prompt_tokens: total, cached_tokens: cached, declarations, bytes_per_token_assumed: bytesPerToken,
  parts: {
    sent_with_every_request: fixed,
    of_which_tool_declarations_estimated: Math.round(declTokens),
    of_which_system_goal_and_notes: Math.round(fixed - declTokens),
    history_beyond_the_first_request: total - fixed,
  },
  images_sent_again: imagesSent,
  note: "History is not split further: the baseline's records hold no sizes of results. Runs from now on record `sent` per request." };
writeFileSync(new URL("./results/tokens.json", import.meta.url), JSON.stringify(out, null, 1) + "\n");
console.log(JSON.stringify(out, null, 1));
