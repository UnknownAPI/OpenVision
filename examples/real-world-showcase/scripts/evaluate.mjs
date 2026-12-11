#!/usr/bin/env node
// Runs a showcase workflow over a dataset profile (one `ov run` per image),
// and aggregates its outcomes against the dataset's own labels.
// With --grid it is a tuning run: every combination of the listed inputs is
// tried on the given profile (use the tuning profile only) and the best by
// balanced accuracy is reported and written. Predictions are never changed.
//
//   node evaluate.mjs <name> <workflow> <category> <profile>
//        [--set '{"input": value}'] [--grid '{"input": [v1, v2]}'] [--record a,b]
//        [--input image_path] [--jobs 6]
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { showcase, extracted, parallel, runWorkflow, binaryMetrics, arg, auroc } from "./common.mjs";

const [name, workflowArg, category, profile] = process.argv.slice(2);
const workflow = resolve(workflowArg);
const set = JSON.parse(arg("set", "{}"));
const grid = JSON.parse(arg("grid", "{}"));
const record = (arg("record", "") || "").split(",").filter(Boolean);
const scoreOutput = arg("score", "");
const imageInput = arg("input", "image_path");
const jobs = Number(arg("jobs", "6"));
const folder = join(extracted, category);
const samples = JSON.parse(readFileSync(join(folder, `${profile}.ovdata.json`), "utf8")).samples;

function combos(g) {
  let out = [{}];
  for (const [k, vs] of Object.entries(g)) out = out.flatMap((c) => vs.map((v) => ({ ...c, [k]: v })));
  return out;
}

async function evaluate(params) {
  const started = performance.now();
  const runs = await parallel(samples, jobs, async (s) => {
    const r = await runWorkflow(workflow, { ...set, ...params, [imageInput]: join(folder, ...s.path.split("/")) });
    return { s, ...r };
  });
  const wall = (performance.now() - started) / 1000;
  const ok = runs.filter((r) => r.ok);
  const outcomes = {};
  for (const r of runs) {
    const key = `${r.s.expected}→${r.ok ? r.out.outcome : "invalid"}`;
    outcomes[key] = (outcomes[key] ?? 0) + 1;
  }
  // Flagged = anything but good (bad, manual_review, unknown, to_clean):
  // the part does not pass unattended.
  const flagged = binaryMetrics(ok.map((r) => ({ predicted: r.out.outcome !== "good", positive: r.s.expected === "defective" })));
  // Rejected = bad only.
  const rejected = binaryMetrics(ok.map((r) => ({ predicted: r.out.outcome === "bad", positive: r.s.expected === "defective" })));
  const balanced = (m) => ((m.tp / Math.max(1, m.tp + m.fn)) + (m.tn / Math.max(1, m.tn + m.fp))) / 2;
  const result = {
    params, samples: runs.length, invalid: runs.length - ok.length, outcomes,
    flagged: { ...flagged, balanced_accuracy: balanced(flagged) },
    rejected: { ...rejected, balanced_accuracy: balanced(rejected) },
    wall_seconds: wall, mean_run_ms: ok.reduce((a, r) => a + r.ms, 0) / Math.max(1, ok.length),
    per_sample: runs.map((r) => ({ id: r.s.metadata.visa_id, expected: r.s.expected, ok: r.ok, outcome: r.out?.outcome, error: r.error,
      ...Object.fromEntries(record.map((k) => [k, r.out?.[k]])) })),
  };
  if (scoreOutput) result.auroc = auroc(ok.map((r) => ({ score: r.out[scoreOutput], positive: r.s.expected === "defective" })));
  return result;
}

const results = [];
for (const params of combos(grid)) {
  const r = await evaluate(params);
  results.push(r);
  console.log(`${name} ${category}/${profile} ${JSON.stringify(params)}: flagged bal.acc ${r.flagged.balanced_accuracy.toFixed(3)} (FA ${r.flagged.fn}, FR ${r.flagged.fp}), rejected bal.acc ${r.rejected.balanced_accuracy.toFixed(3)}, invalid ${r.invalid}${r.auroc !== undefined ? `, AUROC ${r.auroc?.toFixed(3)}` : ""}, ${r.mean_run_ms.toFixed(0)} ms/run`);
}
const best = results.reduce((a, b) => (b.flagged.balanced_accuracy > a.flagged.balanced_accuracy ? b : a));
mkdirSync(join(showcase, "reports", "results"), { recursive: true });
const file = join(showcase, "reports", "results", `${name}-${category}-${profile}.json`);
writeFileSync(file, JSON.stringify({ name, workflow: workflowArg, category, profile, set, grid, best_params: best.params,
  tried: results.map(({ per_sample, ...r }) => r), best }, null, 2) + "\n");
console.log(`best ${JSON.stringify(best.params)} -> ${file}`);
