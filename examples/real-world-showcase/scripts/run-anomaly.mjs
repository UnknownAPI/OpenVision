#!/usr/bin/env node
// Demonstration E driver: for one VisA category
//   1. trains the reference statistics (references profile, train split),
//   2. chooses thresholds on the tuning profile only,
//   3. evaluates the held-out evaluation profile,
// all inference running in OpenVision (`ov resource export`, `ov run`).
// Metrics are aggregated here from OpenVision's JSON outputs; nothing here
// changes a prediction.
//
//   node run-anomaly.mjs <category> [--profile evaluation] [--jobs 4]
//   node run-anomaly.mjs pcb1 --variant hybrid   (Demonstration F: aligned first)
//   node run-anomaly.mjs pcb1 --variant hybrid --out reports/verification/<commit>/hybrid.json   (another output file)
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { ov, showcase, cache, extracted, parallel, auroc, binaryMetrics, runWorkflow, arg, modelSha } from "./common.mjs";

const category = process.argv[2];
if (!category) { console.error("usage: run-anomaly.mjs <category>"); process.exit(2); }
const profile = arg("profile", "evaluation");
const jobs = Number(arg("jobs", "4"));
const folder = join(extracted, category);
const variant = arg("variant", "anomaly");
const hybrid = variant === "hybrid";
const statsDir = join(cache, "statistics", hybrid ? `${category}-aligned` : category);
mkdirSync(statsDir, { recursive: true });
const model = join(cache, "models", "squeezenet_features", "1.0.0", "squeezenet_features.ovmodel.json");
const sha = modelSha(model);
const dataset = (p) => JSON.parse(readFileSync(join(folder, `${p}.ovdata.json`), "utf8"));
const abs = (s) => join(folder, ...s.path.split("/")).replace(/\\/g, "/");

// 1. reference statistics
const refs = dataset("references").samples.map(abs);
const train = hybrid ? join(showcase, "hybrid-inspection", "train_aligned_statistics.ovflow.json") : join(showcase, "anomaly-inspection", "train_reference_statistics.ovflow.json");
for (const output of ["mean", "std"]) {
  const to = join(statsDir, `${output}.ovtensor.json`);
  if (existsSync(to)) continue;
  const started = performance.now();
  ov(["resource", "export", train, "--output", output, "--to", to, "-i", `reference_paths=${JSON.stringify(refs)}`, "-i", `model_sha256=${sha}`, "--json"]);
  console.log(`${category}: ${output} from ${refs.length} references (${((performance.now() - started) / 1000).toFixed(1)} s)`);
}

const evaluate = hybrid ? join(showcase, "hybrid-inspection", "evaluate_hybrid.ovflow.json") : join(showcase, "anomaly-inspection", "evaluate_anomalies.ovflow.json");
const base = { model_sha256: sha, mean_path: join(statsDir, "mean.ovtensor.json"), std_path: join(statsDir, "std.ovtensor.json"), model_path: model };
const truthOf = (s) => (s.metadata.ground_truth_mask ? join(folder, ...s.metadata.ground_truth_mask.split("/")) : "");

async function runAll(samples, extra) {
  return parallel(samples, jobs, async (s) => {
    const r = await runWorkflow(evaluate, { ...base, ...extra, image_path: abs(s), ground_truth_path: truthOf(s) });
    return { sample: s, ...r };
  });
}

function pixelTotals(results) {
  const t = { tp: 0, pred: 0, truth: 0 };
  for (const r of results) if (r.ok) { t.tp += r.out.true_positive_pixels; t.pred += r.out.predicted_pixels; t.truth += r.out.truth_pixels; }
  const precision = t.pred ? t.tp / t.pred : 0, recall = t.truth ? t.tp / t.truth : 0;
  return { ...t, precision, recall, dice: precision + recall ? (2 * precision * recall) / (precision + recall) : 0, iou: t.pred + t.truth - t.tp ? t.tp / (t.pred + t.truth - t.tp) : 0 };
}

// 2. tuning: image threshold maximising F1 on the tuning scores, pixel
//    threshold maximising Dice on the tuning images (a small grid).
const tuning = dataset("tuning").samples;
// epsilon: the value with the best tuning AUROC among a few orders of magnitude.
let bestEps = { auc: -1 };
for (const epsilon of (arg("epsilons", "1,5,20")).split(",").map(Number)) {
  const runs = await runAll(tuning, { pixel_threshold: 1e9, image_threshold: 1e9, epsilon });
  const a = auroc(runs.filter((r) => r.ok).map((r) => ({ score: r.out.score < 0 ? Number.MAX_VALUE : r.out.score, positive: r.sample.expected === "defective" })));
  console.log(`${category}: tuning AUROC ${a.toFixed(3)} with epsilon ${epsilon}`);
  if (a > bestEps.auc) bestEps = { auc: a, epsilon, runs };
}
base.epsilon = bestEps.epsilon;
const tuneRuns = bestEps.runs;
const rank = (r) => (r.out.score < 0 ? Number.MAX_VALUE : r.out.score);
const tuneScores = tuneRuns.filter((r) => r.ok && r.out.score >= 0).map((r) => ({ score: r.out.score, positive: r.sample.expected === "defective" }));
const candidates = [...new Set(tuneScores.map((x) => x.score))].sort((a, b) => a - b);
let best = { f1: -1 };
for (let i = 0; i < candidates.length; i++) {
  const t = i + 1 < candidates.length ? (candidates[i] + candidates[i + 1]) / 2 : candidates[i] + 1;
  const m = binaryMetrics(tuneScores.map((x) => ({ predicted: x.score >= t, positive: x.positive })));
  if (m.f1 > best.f1) best = { ...m, threshold: t };
}
const imageThreshold = best.threshold;
let bestPixel = { dice: -1 };
for (const factor of [0.5, 0.7, 0.85, 1.0]) {
  const p = imageThreshold * factor;
  const runs = await runAll(tuning.filter((s) => s.expected === "defective"), { pixel_threshold: p, image_threshold: imageThreshold });
  const totals = pixelTotals(runs);
  if (totals.dice > bestPixel.dice) bestPixel = { ...totals, threshold: p };
}
console.log(`${category}: tuning F1 ${best.f1.toFixed(3)} at image threshold ${imageThreshold.toFixed(2)}; pixel threshold ${bestPixel.threshold.toFixed(2)} (tuning Dice ${bestPixel.dice.toFixed(3)})`);

// 3. evaluation on held-out images
const evalSamples = dataset(profile).samples;
const started = performance.now();
const runs = await runAll(evalSamples, { pixel_threshold: bestPixel.threshold, image_threshold: imageThreshold });
const wall = (performance.now() - started) / 1000;
const ok = runs.filter((r) => r.ok);
const scored = ok.map((r) => ({ score: rank(r), positive: r.sample.expected === "defective" }));
const decisions = binaryMetrics(ok.map((r) => ({ predicted: r.out.anomalous, positive: r.sample.expected === "defective" })));
const outcomes = {};
for (const r of ok) { const key = `${r.sample.expected} → ${r.out.outcome}`; outcomes[key] = (outcomes[key] ?? 0) + 1; }
const report = {
  demonstration: hybrid ? "F — hybrid: classical localisation and alignment, then the anomaly model on the aligned board, then classical region measurement" : "E — anomaly inspection (frozen SqueezeNet features, per-cell diagonal Gaussian)",
  workflow: evaluate.slice(showcase.length + 1).replace(/\\/g, "/"),
  not_localized: ok.filter((r) => r.out.score < 0).map((r) => ({ id: r.sample.metadata.visa_id, expected: r.sample.expected })),
  auroc_note: hybrid ? "images that could not be localised are ranked as most anomalous (they are never accepted)" : undefined,
  category, profile, model: "showcase.squeezenet_features 1.0.0", model_sha256: sha,
  references: refs.length, tuning_images: tuning.length,
  thresholds: { epsilon: bestEps.epsilon, image: imageThreshold, pixel: bestPixel.threshold, chosen_on: "tuning profile only" },
  evaluated: runs.length, invalid: runs.length - ok.length,
  invalid_reasons: runs.filter((r) => !r.ok).map((r) => ({ sample: r.sample.metadata.visa_id, error: r.error })),
  image_auroc: auroc(scored),
  at_threshold: decisions,
  outcomes,
  pixel: pixelTotals(ok),
  timing: { wall_seconds: wall, mean_run_ms: ok.reduce((a, r) => a + r.ms, 0) / ok.length, note: "per `ov run` process including start-up, model load and statistics load; see benchmarks for warm in-process figures" },
  per_sample: runs.map((r) => ({ id: r.sample.metadata.visa_id, expected: r.sample.expected, ok: r.ok, score: r.out?.score, outcome: r.out?.outcome,
    tp: r.out?.true_positive_pixels, predicted: r.out?.predicted_pixels, truth: r.out?.truth_pixels, error: r.error })),
};
mkdirSync(join(showcase, "reports", "results"), { recursive: true });
const out = arg("out", join(showcase, "reports", "results", `${variant}-${category}-${profile}.json`));
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
console.log(`${category}/${profile}: AUROC ${report.image_auroc.toFixed(3)}, F1 ${decisions.f1.toFixed(3)}, false accept ${decisions.fn}, false reject ${decisions.fp}, pixel Dice ${report.pixel.dice.toFixed(3)} IoU ${report.pixel.iou.toFixed(3)}, invalid ${report.invalid} -> ${out}`);
