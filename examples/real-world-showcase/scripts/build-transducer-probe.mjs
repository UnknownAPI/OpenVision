#!/usr/bin/env node
// Writes reports/repro/find-circle-plausibility/pcb_transducers.ovflow.json:
// the PCB inspection with both transducer circle fits published (centre,
// radius, inliers, RMS, valid), to check D4 (implausible circles)
// independently of the engine's own tests. The inspection itself is
// unchanged.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { showcase } from "./common.mjs";

const text = readFileSync(join(showcase, "pcb-inspection", "inspect_pcb.ovflow.json"), "utf8").split('"../cache/').join('"../../../cache/');
const w = JSON.parse(text);
w.name = "Probe: transducer circle fits of the PCB inspection";
w.description = "inspect_pcb with the two transducer circle fits published (centre, radius, inliers, RMS, valid), for checking D4.";
const ib = w.subgraphs.inspect_board;
const nl = w.subgraphs.not_localized;
const fields = { cx: ["core.float", (s) => `$${s}_value.value.center.x`], cy: ["core.float", (s) => `$${s}_value.value.center.y`], r: ["core.float", (s) => `$${s}_value.value.radius`],
  inliers: ["core.int", (s) => `$${s}.inlier_count`], rms: ["core.float", (s) => `$${s}.rms ?? -1.0`], valid: ["core.bool", (s) => `$${s}.valid`] };
const absent = { "core.float": "-1.0", "core.int": "-1", "core.bool": "false" };
// The fit status is an enum: `to_string` does not accept enums, so it is
// published with its own type. When the board is not localised there is no
// fit; the placeholder `too_few_points` is then paired with localized false.
for (const side of ["left", "right"]) {
  const id = `probe_${side}_status`;
  ib.outputs[id] = { type: "std.fit_status", description: "", source: { node: side, port: "status" } };
  nl.nodes[id] = { type: "std.value.identity", type_version: 1, type_args: { t: "std.fit_status" }, inputs: { value: { const: "too_few_points" } } };
  nl.outputs[id] = { type: "std.fit_status", description: "", source: { node: id, port: "result" } };
  w.outputs[id] = { type: "std.fit_status", description: `${side} transducer fit: status`, source: { node: "inspect", port: id } };
}
for (const side of ["left", "right"]) {
  for (const [f, [type, expr]] of Object.entries(fields)) {
    const id = `probe_${side}_${f}`;
    ib.nodes[id] = { type: "std.value.identity", type_version: 1, inputs: { value: { expression: expr(side) } } };
    ib.outputs[id] = { type, description: "", source: { node: id, port: "result" } };
    nl.nodes[id] = { type: "std.value.identity", type_version: 1, inputs: { value: { expression: absent[type] } } };
    nl.outputs[id] = { type, description: "", source: { node: id, port: "result" } };
    w.outputs[id] = { type, description: `${side} transducer fit: ${f}`, source: { node: "inspect", port: id } };
  }
}
const dir = join(showcase, "reports", "repro", "find-circle-plausibility");
mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, "pcb_transducers.ovflow.json"), JSON.stringify(w, null, 2) + "\n");
console.log("wrote", join(dir, "pcb_transducers.ovflow.json"));
