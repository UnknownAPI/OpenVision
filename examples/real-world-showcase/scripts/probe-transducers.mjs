#!/usr/bin/env node
// Runs the transducer probe (scripts/build-transducer-probe.mjs) over the
// PCB1 evaluation profile and writes each fit: centre, radius, inliers, RMS,
// valid, spacing. With OV=<another build> the same images are measured by
// another build.
//   node scripts/probe-transducers.mjs --out reports/verification/<commit>/transducers.json
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { showcase, extracted, runWorkflow, arg, ovPath } from "./common.mjs";

const workflow = join(showcase, "reports", "repro", "find-circle-plausibility", "pcb_transducers.ovflow.json");
const ids = JSON.parse(readFileSync(join(showcase, "reports", "results", "pcb-pcb1-evaluation.json"), "utf8")).best.per_sample.map((s) => s.id);
const path = (id) => { const [, kind, name] = id.split("/"); return join(extracted, "pcb1", "Data", "Images", kind === "normal" ? "Normal" : "Anomaly", `${name}.JPG`); };
const val = (v) => v;
const rows = new Array(ids.length);
let next = 0;
await Promise.all(Array.from({ length: Number(arg("jobs", "4")) }, async () => {
  while (next < ids.length) {
    const i = next++;
    const r = await runWorkflow(workflow, { image_path: path(ids[i]) });
    const o = r.out ?? {};
    const side = (s) => Object.fromEntries(["cx", "cy", "r", "inliers", "rms", "valid", "status"].map((f) => [f, val(o[`probe_${s}_${f}`])]));
    rows[i] = { id: ids[i], ok: r.ok, error: r.error, outcome: val(o.outcome), localized: val(o.localized), spacing: val(o.transducer_spacing), left: side("left"), right: side("right") };
  }
}));
const out = arg("out", join(showcase, "reports", "verification", "transducers.json"));
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify({ generated_by: "scripts/probe-transducers.mjs", binary: ovPath, rows }, null, 2) + "\n");
console.log(`${rows.filter((r) => r.ok).length} of ${rows.length} completed -> ${out}`);
