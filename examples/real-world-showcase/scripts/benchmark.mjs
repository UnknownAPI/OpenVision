#!/usr/bin/env node
// Warm, in-process timing of every showcase application with `ov bench`
// (release build, diagnostics off), plus the cold per-image cost of
// `ov run` (process start, model and statistics loading) for comparison.
// Writes reports/results/benchmarks.json (or --out <file>) and prints a table.
//
//   node benchmark.mjs [--iterations 20] [--warmup 3]
import { writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { execFileSync } from "node:child_process";
import { cpus, totalmem, release, platform } from "node:os";
import { showcase, extracted, ovPath, runWorkflow, arg, modelSha } from "./common.mjs";

const iterations = Number(arg("iterations", "20"));
const warmup = Number(arg("warmup", "3"));
const img = (cat, f) => join(extracted, cat, "Data", "Images", ...f.split("/"));
const model = join(showcase, "cache", "models", "squeezenet_features", "1.0.0", "squeezenet_features.ovmodel.json");
const sha = modelSha(model);
const cases = [
  { name: "PCB classical (pattern ±180°, alignment, golden, ORB, presence, geometry)", workflow: "pcb-inspection/inspect_pcb.ovflow.json", inputs: { image_path: img("pcb1", "Anomaly/039.JPG") } },
  { name: "PCB anomaly, AI only (SqueezeNet features, per-cell statistics)", workflow: "anomaly-inspection/inspect_anomalies.ovflow.json", inputs: { image_path: img("pcb1", "Anomaly/039.JPG"), model_sha256: sha, mean_path: join(showcase, "cache/statistics/pcb1/mean.ovtensor.json"), std_path: join(showcase, "cache/statistics/pcb1/std.ovtensor.json"), epsilon: 20 } },
  { name: "PCB hybrid (localise, align, AI anomaly, blob measurement)", workflow: "hybrid-inspection/inspect_hybrid.ovflow.json", inputs: { image_path: img("pcb1", "Anomaly/039.JPG"), model_sha256: sha } },
  { name: "Capsules multi-component (segmentation, watershed, per-capsule for_each)", workflow: "multi-component/inspect_capsules.ovflow.json", inputs: { image_path: img("capsules", "Normal/000.JPG") } },
  { name: "Surface, macaroni1 (Otsu, care region, std.inspect.surface)", workflow: "surface-inspection/inspect_surface.ovflow.json", inputs: { image_path: img("macaroni1", "Anomaly/000.JPG"), tolerance: 20, edge_margin: 12 } },
  { name: "Part count built over MCP", workflow: "mcp-session/part_count.ovflow.json", inputs: { image_path: img("macaroni1", "Normal/0000.JPG") } },
];

const results = [];
for (const c of cases) {
  const args = ["bench", join(showcase, c.workflow), "--json", "--diagnostics", "off", "--iterations", String(iterations), "--warmup", String(warmup)];
  for (const [k, v] of Object.entries(c.inputs)) args.push("-i", `${k}=${typeof v === "string" ? v : JSON.stringify(v)}`);
  const doc = JSON.parse(execFileSync(ovPath, args, { encoding: "utf8", maxBuffer: 64 << 20, env: process.env }));
  const run = doc.run ?? doc.report?.run ?? doc.total ?? doc.statistics;
  const nodes = (doc.nodes ?? doc.report?.nodes ?? []).map((n) => ({ node: n.node, type: n.node_type, mean_ms: n.stats.mean_ns / 1e6 })).sort((a, b) => b.mean_ms - a.mean_ms);
  const cold = [];
  for (let i = 0; i < 3; i++) { const r = await runWorkflow(join(showcase, c.workflow), c.inputs); if (r.ok) cold.push(r.ms); }
  const ms = (ns) => (ns === undefined ? undefined : ns / 1e6);
  const entry = { name: c.name, workflow: c.workflow, iterations, warmup,
    warm_ms: { min: ms(run?.min_ns), median: ms(run?.median_ns), mean: ms(run?.mean_ns), p95: ms(run?.p95_ns), max: ms(run?.max_ns) },
    cold_ov_run_ms: cold, slowest_nodes: nodes.slice(0, 5) };
  results.push(entry);
  console.log(`${c.name}: warm median ${entry.warm_ms.median?.toFixed(1)} ms (p95 ${entry.warm_ms.p95?.toFixed(1)}), cold ov run ${cold.map((x) => x.toFixed(0)).join("/")} ms; slowest ${nodes.slice(0, 3).map((n) => `${n.node} ${n.mean_ms.toFixed(1)}`).join(", ")}`);
  if (!run) console.log("  (unexpected bench JSON keys: " + Object.keys(doc).join(",") + ")");
}
const cpu = cpus()[0]?.model ?? "unknown";
const report = { generated_by: "scripts/benchmark.mjs", machine: { platform: platform(), release: release(), cpu, logical_cores: cpus().length, memory_gb: +(totalmem() / 2 ** 30).toFixed(1) },
  build: "release, features opencv,onnx; ONNX Runtime 1.32.0 CPU execution provider", binary: ovPath, note: "warm = ov bench in one process after warm-up (model and statistics loaded once); cold = one `ov run` process per image including start-up and loading", results };
mkdirSync(join(showcase, "reports", "results"), { recursive: true });
const out = arg("out", join(showcase, "reports", "results", "benchmarks.json"));
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
