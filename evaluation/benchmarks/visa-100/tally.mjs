#!/usr/bin/env node
// Sums every recorded run in results/: per run, per stage and in total.
// Nothing is left out: failed runs and harness reference completions count.
import { readdirSync, readFileSync } from "node:fs";
const rows = [];
for (const f of readdirSync(new URL("./results/", import.meta.url)).filter((f) => f.endsWith(".json") && f !== "tally.json").sort()) {
  const r = JSON.parse(readFileSync(new URL(`./results/${f}`, import.meta.url), "utf8"));
  if (r.kind) { rows.push({ file: f, stage: r.stage, kind: r.kind, passed: null, calls: r.steps.length, errors: r.steps.filter((s) => !s.ok).length, cost: 0 }); continue; }
  const last = r.rechecks?.filter((c) => !c.void).at(-1)?.check ?? r.check;
  const calls = r.calls ?? [];
  const byKind = {};
  for (const c of calls.filter((c) => !c.ok)) byKind[c.code ?? "other"] = (byKind[c.code ?? "other"] ?? 0) + 1;
  rows.push({ file: f, stage: r.stage, kind: "agent", passed: !!last?.passed, first_verdict: !!r.check?.passed,
    calls: calls.length, errors: calls.filter((c) => !c.ok).length, errors_by_code: byKind,
    parallel_turns: (r.turns ?? []).filter((t) => (t.tool_calls ?? 0) > 1).length, turns: (r.turns ?? []).length,
    prompt_tokens: r.usage?.prompt_tokens ?? 0, completion_tokens: r.usage?.completion_tokens ?? 0,
    cost: r.usage?.cost ?? 0, seconds: r.seconds ?? null, stop: r.stop ?? null, test_uses: r.leakage?.test_uses?.length ?? null });
}
const sum = (k, xs = rows) => xs.reduce((a, r) => a + (r[k] ?? 0), 0);
const stages = {};
for (const r of rows) (stages[r.stage] ??= []).push(r);
const total = { runs: rows.filter((r) => r.kind === "agent").length, calls: sum("calls", rows.filter((r) => r.kind === "agent")),
  errors: sum("errors", rows.filter((r) => r.kind === "agent")), prompt_tokens: sum("prompt_tokens"), completion_tokens: sum("completion_tokens"), cost: +sum("cost").toFixed(4) };
const codes = {};
for (const r of rows) for (const [k, v] of Object.entries(r.errors_by_code ?? {})) codes[k] = (codes[k] ?? 0) + v;
console.log(JSON.stringify({ total, error_codes: codes, stages: Object.fromEntries(Object.entries(stages).map(([s, xs]) => [s, {
  attempts: xs.filter((r) => r.kind === "agent").length, passed: xs.some((r) => r.passed), reference: xs.some((r) => r.kind !== "agent"),
  calls: sum("calls", xs.filter((r) => r.kind === "agent")), errors: sum("errors", xs.filter((r) => r.kind === "agent")),
  tokens: sum("prompt_tokens", xs) + sum("completion_tokens", xs), cost: +sum("cost", xs).toFixed(3),
  seconds: sum("seconds", xs) }])), runs: rows }, null, 1));
