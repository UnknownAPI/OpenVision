// Shared helpers of the showcase drivers: where things are, running `ov`,
// bounded parallelism and evaluation metrics. Metrics only aggregate what
// OpenVision computed; they never alter a prediction.
import { execFile, execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
export const showcase = resolve(here, "..");
export const repo = resolve(showcase, "..", "..");
export const cache = resolve(process.env.OV_SHOWCASE_CACHE ?? join(showcase, "cache"));
export const extracted = join(cache, "visa", "extracted");
export const ovPath = process.env.OV ?? join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");

// ONNX Runtime: the same lookup as native/onnxruntime/env.sh.
if (!process.env.ORT_DYLIB_PATH && !process.env.OV_ONNXRUNTIME) {
  const lib = join(repo, "native", "onnxruntime", "dist", "windows-x64", "onnxruntime-win-x64-1.32.0", "lib", "onnxruntime.dll");
  if (existsSync(lib)) process.env.ORT_DYLIB_PATH = lib;
}

export function arg(name, fallback) {
  const i = process.argv.indexOf(`--${name}`);
  return i >= 0 ? process.argv[i + 1] : fallback;
}

export function ov(args) {
  return execFileSync(ovPath, args, { maxBuffer: 1 << 28 }).toString();
}

export function modelSha(resource) {
  return ov(["resource", "inspect", resource, "--json"]).match(/sha256:[0-9a-f]{64}/)[0];
}

// One `ov run --json`; returns { ok, out (plain values of outputs), ms, error }.
export function runWorkflow(workflow, inputs, extraArgs = []) {
  const args = ["run", workflow, "--json", "--diagnostics", "off", "--trace", "minimal", ...extraArgs];
  for (const [k, v] of Object.entries(inputs)) args.push("-i", `${k}=${typeof v === "string" ? v : JSON.stringify(v)}`);
  const started = performance.now();
  return new Promise((resolve) => {
    execFile(ovPath, args, { maxBuffer: 1 << 28 }, (err, stdout) => {
      const ms = performance.now() - started;
      let doc;
      try { doc = JSON.parse(stdout); } catch { return resolve({ ok: false, ms, error: String(err).slice(0, 400) }); }
      if (doc.error) return resolve({ ok: false, ms, error: `${doc.error.code}: ${doc.error.message}` });
      const out = {};
      let invalid = null;
      for (const [k, o] of Object.entries(doc.outputs ?? {})) {
        if (o.validity?.state !== "valid") invalid ??= `${k}: ${JSON.stringify(o.validity)}`;
        out[k] = plain(o.value);
      }
      const failed = (doc.nodes ?? []).filter((n) => n.status === "failed").map((n) => `${n.node}: ${n.error?.code ?? ""} ${n.error?.message ?? ""}`);
      resolve({ ok: !invalid, ms, out, doc, error: invalid ? `${invalid} ${failed.join("; ")}` : undefined });
    });
  });
}

// Run outputs as plain JS values (lists, structures, optionals, quantities).
export function plain(v) {
  if (v === null || typeof v !== "object") return v;
  if (Array.isArray(v)) return v.map(plain);
  if (v.kind === "list") return (v.items ?? []).map(plain);
  if ("fields" in v && Array.isArray(v.fields)) return Object.fromEntries(v.fields.map((f) => [f.name, plain(f.value)]));
  if (v.kind === "optional") return v.value === undefined || v.value === null ? null : plain(v.value);
  if (v.kind === "struct" && Array.isArray(v.fields)) return Object.fromEntries(v.fields.map((f) => [f.name, plain(f.value)]));
  if (v.kind === "enum") return v.variant ?? v.value;
  return v;
}

export async function parallel(items, jobs, fn) {
  const results = new Array(items.length);
  let next = 0;
  await Promise.all(Array.from({ length: Math.min(jobs, items.length) }, async () => {
    while (next < items.length) { const i = next++; results[i] = await fn(items[i], i); }
  }));
  return results;
}

// Rank-based AUROC with ties counted as half.
export function auroc(scored) {
  const pos = scored.filter((x) => x.positive), neg = scored.filter((x) => !x.positive);
  if (!pos.length || !neg.length) return null;
  let sum = 0;
  for (const p of pos) for (const n of neg) sum += p.score > n.score ? 1 : p.score === n.score ? 0.5 : 0;
  return sum / (pos.length * neg.length);
}

// predicted/positive: true = anomalous/defective.
export function binaryMetrics(rows) {
  const tp = rows.filter((r) => r.predicted && r.positive).length;
  const fp = rows.filter((r) => r.predicted && !r.positive).length;
  const fn = rows.filter((r) => !r.predicted && r.positive).length;
  const tn = rows.filter((r) => !r.predicted && !r.positive).length;
  const precision = tp + fp ? tp / (tp + fp) : 0, recall = tp + fn ? tp / (tp + fn) : 0;
  return { tp, fp, fn, tn, accuracy: (tp + tn) / Math.max(1, rows.length), precision, recall,
    f1: precision + recall ? (2 * precision * recall) / (precision + recall) : 0,
    false_accept_rate: tp + fn ? fn / (tp + fn) : 0, false_reject_rate: fp + tn ? fp / (fp + tn) : 0 };
}
