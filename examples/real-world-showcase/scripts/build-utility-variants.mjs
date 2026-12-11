#!/usr/bin/env node
// Variants of showcase workflows that replace a workaround with a utility
// added after the baseline (M6.5 commit 94abdf4): G1 std.image.info, G2
// std.image.to_gray8, G6 magnitude/count/replace/upper/trim. The originals
// are unchanged; the variants are written to reports/repro/utilities/ and
// derived from the originals so that they stay comparable.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { showcase } from "./common.mjs";

const dir = join(showcase, "reports", "repro", "utilities");
mkdirSync(dir, { recursive: true });
const load = (p) => JSON.parse(readFileSync(join(showcase, p), "utf8").split('"../cache/').join('"../../../cache/'));
const save = (name, w) => { writeFileSync(join(dir, name), JSON.stringify(w, null, 2) + "\n"); console.log("wrote", name); };
const id = (expression) => ({ type: "std.value.identity", type_version: 1, inputs: { value: { expression } } });

// G1 + G6 magnitude, hybrid: label the placed 55 × 55 decode mask directly
// (no resize to source size, no tensor detour for the size) and write the
// size rule on the region's area in board pixels instead of its pixel count.
{
  const w = load("hybrid-inspection/inspect_hybrid.ovflow.json");
  w.name = "Hybrid PCB inspection — variant with utilities (G1, G6)";
  const g = w.subgraphs.inspect_aligned;
  for (const n of ["mask_full", "mask_size", "mask_size_pixels"]) delete g.nodes[n];
  g.nodes.labels.inputs.mask = { connection: { node: "decode", port: "mask" } };
  g.outputs.mask = { ...g.outputs.mask, description: "Anomalous cells: the 55 × 55 decode mask placed over the aligned board.", source: { node: "decode", port: "mask" } };
  g.nodes.largest = id("if $regions.count > 0 then magnitude($regions.blobs[0].area) else 0.0");
  g.outputs.largest_region.type = "core.float";
  w.subgraphs.not_localized.nodes.largest = id("-1.0");
  w.subgraphs.not_localized.outputs.largest_region.type = "core.float";
  w.outputs.largest_region.type = "core.float";
  w.nodes.aligned_info = { type: "std.image.info", type_version: 1, inputs: { image: { connection: { node: "inspect", port: "aligned" } } } };
  for (const [port, type] of [["width", "core.int"], ["height", "core.int"], ["frame", "core.string"], ["origin", "std.point2d"]]) w.outputs[`aligned_${port}`] = { type, description: `std.image.info ${port} of the aligned board`, source: { node: "aligned_info", port } };
  save("hybrid_utilities.ovflow.json", w);
}

// G6 replace/upper/trim, identification: an explicit, workflow-level
// normalisation of the confusable O/0 pair, kept beside the raw reading.
{
  const w = load("identification/read_board_marking.ovflow.json");
  w.name = "Board identification — variant with an explicit O/0 normalisation (G6)";
  w.nodes.normalized = id('replace(upper(trim($read.text)), "O", "0")');
  w.nodes.matches_normalized = id("$normalized.result == @expected_marking");
  w.outputs.normalized_text = { type: "core.string", description: "The reading with O replaced by 0 (a decision of this workflow, for a marking known to contain no letter O).", source: { node: "normalized", port: "result" } };
  w.outputs.matches_normalized = { type: "core.bool", description: "Normalised reading equals the expected marking.", source: { node: "matches_normalized", port: "result" } };
  save("ocr_normalized.ovflow.json", w);
}

// G6 count + G2 to_gray8, capsules: count statuses directly; threshold the
// gray32f Lab colour distance automatically (Otsu after to_gray8).
{
  const w = load("multi-component/inspect_capsules.ovflow.json");
  w.name = "Capsules — variant with count() and to_gray8 → Otsu (G2, G6)";
  w.nodes.defects_counted = id('count($capsules.status, "defect")');
  w.outputs.defects_counted = { type: "core.int", description: "count($capsules.status, \"defect\")", source: { node: "defects_counted", port: "result" } };
  w.nodes.distance_8 = { type: "std.image.to_gray8", type_version: 1, inputs: { image: { connection: { node: "distance", port: "distance" } } } };
  w.nodes.distance_otsu = { type: "opencv.imgproc.otsu_threshold", type_version: 1, inputs: { image: { connection: { node: "distance_8", port: "image" } } } };
  w.outputs.distance_low = { type: "core.float", description: "to_gray8 lower limit used", source: { node: "distance_8", port: "low" } };
  w.outputs.distance_high = { type: "core.float", description: "to_gray8 upper limit used", source: { node: "distance_8", port: "high" } };
  w.outputs.distance_otsu_threshold = { type: "core.float", description: "Otsu threshold on the 8-bit distance", source: { node: "distance_otsu", port: "threshold" } };
  w.nodes.distance_nan = id(".nan");
  w.outputs.distance_nan = { type: "core.int", description: "NaN pixels counted by to_gray8", source: { node: "distance_8", port: "nan" } };
  delete w.nodes.distance_nan;
  save("capsules_utilities.ovflow.json", w);
}
