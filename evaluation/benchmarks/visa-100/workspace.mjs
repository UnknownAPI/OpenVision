#!/usr/bin/env node
// Makes the benchmark's project folder: the 100 images of selection.json as
// VisA delivers them (pictures, masks of the anomalous ones, a table of labels
// and the fixed partitions), and nothing else: no workflow, no hint of a
// method. The agent's MCP server has this folder as its only root.
//
//   node workspace.mjs <target folder> [VisA extraction folder]
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const target = process.argv[2];
if (!target) throw new Error("usage: node workspace.mjs <target folder> [VisA extraction folder]");
const source = process.argv[3] ?? join(here, "../../../examples/real-world-showcase/cache/visa/extracted");
const selection = JSON.parse(readFileSync(join(here, "selection.json"), "utf8"));
if (existsSync(join(target, "pcb"))) throw new Error(`${target} already holds a workspace`);

// Names say nothing of the label or the partition.
const flat = (path) => `pcb_${createHash("sha256").update(path).digest("hex").slice(0, 8)}`;
const rows = ["image,label,mask,partition"];
const ordered = [...selection.images].sort((a, b) => (flat(a.image) < flat(b.image) ? -1 : 1));
for (const r of ordered) {
  const name = flat(r.image);
  mkdirSync(join(target, "pcb/images"), { recursive: true });
  copyFileSync(join(source, r.image), join(target, "pcb/images", `${name}.jpg`));
  let mask = "";
  if (r.mask) {
    mkdirSync(join(target, "pcb/masks"), { recursive: true });
    copyFileSync(join(source, r.mask), join(target, "pcb/masks", `${name}.png`));
    mask = `masks/${name}.png`;
  }
  rows.push(`images/${name}.jpg,${r.label},${mask},${r.partition}`);
}
writeFileSync(join(target, "pcb/labels.csv"), rows.join("\n") + "\n");
writeFileSync(join(target, "pcb/README.txt"), `Printed circuit boards (VisA, category pcb1; Zou et al., Amazon; CC BY 4.0).
100 photographs, 1404 x 1070. labels.csv: one row per image with its label (normal or
anomaly), the mask of the anomaly (white pixels; empty for normal images) and the partition
fixed for this benchmark (train, validation, test). The test partition is for the final
evaluation only.
`);
console.log(`${selection.images.length} images in ${target}`);
