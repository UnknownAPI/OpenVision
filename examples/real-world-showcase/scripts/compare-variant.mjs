#!/usr/bin/env node
// Runs a workflow variant over the images of a recorded evaluation and
// compares the chosen outputs with the recorded per-sample values.
//   node scripts/compare-variant.mjs <variant.ovflow.json> <reference.json> <outputs,comma,separated> --out <file>
// <reference.json> is a showcase result with per_sample (or best.per_sample)
// entries {id, outcome, ...}; ids are VisA ids such as pcb1/normal/0617.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { showcase, extracted, runWorkflow, arg, ovPath } from "./common.mjs";

const [variant, reference, outputs] = process.argv.slice(2);
const ref = JSON.parse(readFileSync(resolve(reference), "utf8"));
const samples = ref.per_sample ?? ref.best.per_sample;
const path = (id) => { const [cat, kind, name] = id.split("/"); return join(extracted, cat, "Data", "Images", kind === "normal" ? "Normal" : "Anomaly", `${name}.JPG`); };
const rows = new Array(samples.length);
let next = 0;
await Promise.all(Array.from({ length: Number(arg("jobs", "4")) }, async () => {
  while (next < samples.length) {
    const i = next++;
    const r = await runWorkflow(resolve(variant), { image_path: path(samples[i].id) });
    rows[i] = { id: samples[i].id, expected: samples[i].expected, ok: r.ok, error: r.error, reference_outcome: samples[i].outcome,
      ...Object.fromEntries(outputs.split(",").map((k) => [k, r.out?.[k]])) };
  }
}));
const same = rows.filter((r) => r.outcome === r.reference_outcome).length;
const out = arg("out", join(showcase, "reports", "verification", "variant.json"));
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify({ generated_by: "scripts/compare-variant.mjs", binary: ovPath, variant, reference, completed: rows.filter((r) => r.ok).length, same_outcome: same, rows }, null, 2) + "\n");
console.log(`${rows.filter((r) => r.ok).length} of ${rows.length} completed; same outcome as the reference: ${same} -> ${out}`);
