#!/usr/bin/env node
// Independent cross-check of an OpenVision build against the showcase:
// the five application suites, the reproductions of D1 and D4, the utility
// variants (held-out, compared with the recorded results), the transducer
// probe (compared with the D4 verification), and the MCP checks of D2, D3,
// D6, G8 and G12. Writes one summary.
//   OV=<ov> OV_MCP=<ov-mcp> node scripts/cross-check.mjs --label <commit> [--out-dir reports/verification/<commit>]
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { showcase, ovPath, arg } from "./common.mjs";

const label = arg("label", "candidate");
const dir = arg("out-dir", join(showcase, "reports", "verification", label));
mkdirSync(dir, { recursive: true });
const summary = { generated_by: "scripts/cross-check.mjs", label, ov: ovPath, ov_mcp: process.env.OV_MCP, suites: {}, comparisons: {}, mcp: {} };

const suites = [
  "hybrid-inspection/inspect_hybrid", "pcb-inspection/inspect_pcb", "multi-component/inspect_capsules",
  "surface-inspection/inspect_surface", "identification/read_board_marking",
  "reports/repro/blobs-tiny-component/repro", "reports/repro/blobs-placed-mask/hybrid_direct_labels",
  "reports/repro/find-circle-plausibility/pcb_transducers",
];
for (const s of suites) {
  const r = spawnSync(ovPath, ["test", join(showcase, `${s}.ovtest.json`)], { encoding: "utf8" });
  const text = `${r.stdout}${r.stderr}`;
  const m = text.match(/(\d+) of (\d+) cases passed/);
  summary.suites[s] = { passed: m ? Number(m[1]) : null, total: m ? Number(m[2]) : null, failed: text.split("\n").filter((l) => l.startsWith("FAIL")) };
  console.log(`${s}: ${m ? m[0] : "no result"}`);
}

const node = (script, args) => execFileSync(process.execPath, [join(showcase, "scripts", script), ...args], { encoding: "utf8", env: process.env, maxBuffer: 1 << 26 });
const variants = [
  ["hybrid", "reports/repro/utilities/hybrid_utilities.ovflow.json", "reports/verification/75daafe/hybrid-pcb1-evaluation.json", "outcome,score,largest_region,localized"],
  ["ocr", "reports/repro/utilities/ocr_normalized.ovflow.json", "reports/results/ocr-pcb1-evaluation.json", "outcome,text,normalized_text,matches,matches_normalized,localized"],
  ["capsules", "reports/repro/utilities/capsules_utilities.ovflow.json", "reports/results/capsules-capsules-evaluation.json", "outcome,defective_capsules,defects_counted,distance_otsu_threshold,distance_nan"],
];
for (const [name, wf, ref, outs] of variants) {
  const out = join(dir, `variant-${name}.json`);
  node("compare-variant.mjs", [wf, ref, outs, "--out", out]);
  const v = JSON.parse(readFileSync(out, "utf8"));
  const rows = v.rows;
  const extra = name === "ocr" ? { normalized_matches: rows.filter((r) => r.localized && r.matches_normalized).length, localized: rows.filter((r) => r.localized).length }
    : name === "capsules" ? { count_equals_sum: rows.filter((r) => r.defects_counted === r.defective_capsules).length } : {};
  summary.comparisons[`variant ${name}`] = { completed: v.completed, same_outcome_as_reference: v.same_outcome, of: rows.length, ...extra };
  console.log(`variant ${name}: ${JSON.stringify(summary.comparisons[`variant ${name}`])}`);
}

{
  const out = join(dir, "transducers.json");
  node("probe-transducers.mjs", ["--out", out]);
  const a = JSON.parse(readFileSync(join(showcase, "reports", "verification", "f31d8a4", "transducers.json"), "utf8")).rows;
  const b = JSON.parse(readFileSync(out, "utf8")).rows;
  const key = (o) => JSON.stringify([o.outcome, o.spacing, o.left.valid, o.right.valid, o.left.r, o.right.r, o.left.status, o.right.status]);
  const differ = b.filter((r, i) => key(r) !== key(a[i])).map((r) => r.id);
  summary.comparisons["transducer probe vs f31d8a4"] = { completed: b.filter((r) => r.ok).length, identical: b.length - differ.length, of: b.length, differ };
  console.log(`transducers: ${JSON.stringify(summary.comparisons["transducer probe vs f31d8a4"])}`);
}

for (const [name, script] of [["nested diagnostics and images (D2, D3)", "verify-nested-mcp.mjs"], ["batch agreement and overrides (D6, G8)", "verify-batch-mcp.mjs"], ["save into new folders (G12)", "verify-save-folders.mjs"]]) {
  const out = join(dir, script.replace("verify-", "mcp-").replace(".mjs", ".json"));
  node(script, ["--out", out, ...(script === "verify-nested-mcp.mjs" ? ["--no-preview"] : [])]);
  summary.mcp[name] = JSON.parse(readFileSync(out, "utf8")).steps.map((s) => ({ name: s.name, ok: s.ok, code: s.value?.code ?? s.code }));
  console.log(`${name}: ${summary.mcp[name].map((s) => (s.ok ? "✓" : `✗${s.code ?? ""}`)).join(" ")}`);
}
writeFileSync(join(dir, "cross-check.json"), JSON.stringify(summary, null, 2) + "\n");
console.log(`-> ${join(dir, "cross-check.json")}`);
