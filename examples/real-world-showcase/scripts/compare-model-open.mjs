#!/usr/bin/env node
// Compares the per-run cost of `ai.model.open` between two OpenVision builds
// (for example the showcase baseline and a later fix). The builds run
// alternately, round by round, so that machine load affects both alike.
//
//   node scripts/compare-model-open.mjs <ov-a> <label-a> <ov-b> <label-b> [--rounds 3] [--out file]
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { showcase, extracted, arg, modelSha } from "./common.mjs";

const [a, labelA, b, labelB] = process.argv.slice(2);
const rounds = Number(arg("rounds", "3"));
const img = join(extracted, "pcb1", "Data", "Images", "Anomaly", "039.JPG");
const sha = modelSha(join(showcase, "cache", "models", "squeezenet_features", "1.0.0", "squeezenet_features.ovmodel.json"));
const cases = [
  { name: "AI only", workflow: "anomaly-inspection/inspect_anomalies.ovflow.json", inputs: { image_path: img, model_sha256: sha, mean_path: join(showcase, "cache/statistics/pcb1/mean.ovtensor.json"), std_path: join(showcase, "cache/statistics/pcb1/std.ovtensor.json"), epsilon: 20 } },
  { name: "hybrid", workflow: "hybrid-inspection/inspect_hybrid.ovflow.json", inputs: { image_path: img, model_sha256: sha } },
];
const rows = [];
for (let r = 1; r <= rounds; r++) {
  for (const [ov, label] of [[a, labelA], [b, labelB]]) {
    for (const c of cases) {
      const args = ["bench", join(showcase, c.workflow), "--json", "--diagnostics", "off", "--iterations", "10", "--warmup", "2"];
      for (const [k, v] of Object.entries(c.inputs)) args.push("-i", `${k}=${typeof v === "string" ? v : JSON.stringify(v)}`);
      const doc = JSON.parse(execFileSync(ov, args, { encoding: "utf8", maxBuffer: 64 << 20 }));
      const run = doc.run ?? doc.report?.run ?? doc.total ?? doc.statistics;
      const open = (doc.nodes ?? doc.report?.nodes ?? []).filter((n) => n.node_type === "ai.model.open");
      const row = { round: r, build: label, case: c.name, run_median_ms: run.median_ns / 1e6,
        model_open_mean_ms: open.map((n) => n.stats.mean_ns / 1e6), model_open_median_ms: open.map((n) => (n.stats.median_ns ?? NaN) / 1e6) };
      rows.push(row);
      console.log(`round ${r} ${label.padEnd(10)} ${c.name.padEnd(8)} run median ${row.run_median_ms.toFixed(1)} ms; ai.model.open mean ${row.model_open_mean_ms.map((x) => x.toFixed(2)).join(", ")} ms`);
    }
  }
}
const out = arg("out", join(showcase, "reports", "verification", "model-open.json"));
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify({ generated_by: "scripts/compare-model-open.mjs", builds: { [labelA]: a, [labelB]: b }, image: "pcb1/Anomaly/039", rows }, null, 2) + "\n");
