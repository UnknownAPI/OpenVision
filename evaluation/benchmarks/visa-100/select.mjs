#!/usr/bin/env node
// The fixed selection of the VisA-100 benchmark: 100 images of VisA's pcb1
// (CC BY 4.0), 60 normal and 40 anomalous with masks, ordered by the SHA-256 of
// their path so that the choice depends on nothing but the names, and split by
// the same order into train 60, validation 20 and test 20 (locked), each with
// the same share of anomalies. Reads VisA's split file as fetched by
// examples/real-world-showcase/scripts/visa.mjs; writes selection.json here.
//
//   node select.mjs [path to 1cls.csv]
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const csv = process.argv[2] ?? join(here, "../../../examples/real-world-showcase/cache/visa/1cls.csv");
const rows = readFileSync(csv, "utf8").trim().split(/\r?\n/).slice(1).map((l) => l.split(","));
const pcb = rows.filter((r) => r[0] === "pcb1").map(([, , label, image, mask]) => ({ label, image, mask: mask || null }));
const order = (r) => createHash("sha256").update(r.image).digest("hex");
const pick = (label, n) => pcb.filter((r) => r.label === label).sort((a, b) => (order(a) < order(b) ? -1 : 1)).slice(0, n);
const normal = pick("normal", 60);
const anomaly = pick("anomaly", 40);
if (normal.length !== 60 || anomaly.length !== 40) throw new Error(`pcb1 has too few images: ${normal.length} normal, ${anomaly.length} anomalous`);
const split = (list, test, validation) => list.map((r, i) => ({ ...r, partition: i < test ? "test" : i < test + validation ? "validation" : "train" }));
const images = [...split(normal, 12, 12), ...split(anomaly, 8, 8)].sort((a, b) => (a.image < b.image ? -1 : 1));
const count = (p, l) => images.filter((r) => r.partition === p && r.label === l).length;
const selection = {
  format: "openvision.benchmark-selection",
  format_version: 1,
  source: { dataset: "VisA (Zou et al., Amazon)", licence: "CC BY 4.0", category: "pcb1", split_file: "1cls.csv" },
  rule: "60 normal and 40 anomalous images with the lowest SHA-256 of their path; the first 12 normal and 8 anomalous of each order to test, the next to validation, the rest to train",
  partitions: Object.fromEntries(["train", "validation", "test"].map((p) => [p, { normal: count(p, "normal"), anomaly: count(p, "anomaly") }])),
  locked: ["test"],
  images,
};
writeFileSync(join(here, "selection.json"), JSON.stringify(selection, null, 2) + "\n");
console.log(JSON.stringify(selection.partitions));
