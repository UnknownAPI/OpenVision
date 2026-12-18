#!/usr/bin/env node
// Compares two series of benchmark runs stage by stage, from the records in
// results/ only: attempts, passes (a later recheck counts when there is
// one), calls, refusals, cost, tokens, and what the requests carried by kind
// (characters summed over the turns: tool declarations, results, images).
//
//   node compare.mjs --a <workspace suffix> --b <workspace suffix> [--a-also REGEX] [--json FILE]
//
// --a-also adds runs of series A whose file names match (a stage run in a
// temporary folder records no workspace).
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const results = join(dirname(fileURLToPath(import.meta.url)), "results");
const arg = (n) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : undefined; };
const series = { a: arg("a"), b: arg("b") };
if (!series.a || !series.b) throw new Error("usage: node compare.mjs --a <workspace suffix> --b <workspace suffix>");

const records = readdirSync(results).filter((f) => /-stage\d+/.test(f) && f.endsWith(".json")).sort()
  .map((f) => ({ file: f, ...JSON.parse(readFileSync(join(results, f), "utf8")) }));
const passed = (r) => (r.rechecks?.length ? r.rechecks.at(-1).check : r.check)?.passed === true;

const table = {};
for (const [key, suffix] of Object.entries(series)) {
  const also = key === "a" && arg("a-also") ? new RegExp(arg("a-also")) : null;
  for (const r of records.filter((r) => (r.workspace ?? "").replaceAll("\\", "/").endsWith(suffix) || (also && !r.workspace && also.test(r.file)))) {
    const row = (table[r.stage] ??= {})[key] ??= { attempts: 0, passed: false, calls: 0, refused: 0, cost: 0,
      prompt_tokens: 0, completion_tokens: 0, sent: { tools: 0, results: 0, images: 0, assistant: 0 }, harness: 0 };
    if (/reference/.test(r.file)) { row.harness += 1; continue; }
    row.attempts += 1;
    row.passed ||= passed(r);
    row.calls += r.calls?.length ?? 0;
    row.refused += (r.calls ?? []).filter((c) => !c.ok).length;
    row.cost += r.usage?.cost ?? 0;
    row.prompt_tokens += r.usage?.prompt_tokens ?? 0;
    row.completion_tokens += r.usage?.completion_tokens ?? 0;
    for (const t of r.turns ?? []) for (const k of Object.keys(row.sent)) row.sent[k] += t.sent?.[k] ?? 0;
  }
}

const total = { a: {}, b: {} };
const line = (cells) => `| ${cells.join(" | ")} |`;
console.log(line(["Stage", "A attempts", "A passed", "A calls", "A cost", "B attempts", "B passed", "B calls", "B cost"]));
console.log(line(Array(9).fill("---")));
for (const [stage, row] of Object.entries(table).sort((x, y) => x[0] - y[0])) {
  const cell = (r) => r ? [r.attempts + (r.harness ? ` +${r.harness} harness` : ""), r.passed ? "yes" : "no", `${r.calls} (${r.refused} refused)`, r.cost.toFixed(3)] : ["-", "-", "-", "-"];
  console.log(line([stage, ...cell(row.a), ...cell(row.b)]));
  for (const k of ["a", "b"]) if (row[k]) for (const [f, v] of Object.entries(row[k]))
    if (typeof v === "number") total[k][f] = (total[k][f] ?? 0) + v;
    else if (f === "passed") total[k].passed = (total[k].passed ?? 0) + (v ? 1 : 0);
    else if (f === "sent") for (const [s, n] of Object.entries(v)) total[k][`sent_${s}`] = (total[k][`sent_${s}`] ?? 0) + n;
}
console.log(JSON.stringify(total, null, 1));
if (arg("json")) writeFileSync(arg("json"), JSON.stringify({ series, table, total }, null, 1) + "\n");
