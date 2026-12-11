#!/usr/bin/env node
// Feature-coverage matrix of the showcase: what OpenVision capability each
// application exercises on real images, with evidence and an honest status.
// The node types and structured operations actually used are read from the
// workflow files; the feature list below states where each feature is used
// and what was not possible. Writes reports/feature-coverage.json and .md.
import { readdirSync, readFileSync, writeFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { showcase } from "./common.mjs";

const files = [];
(function walk(d) {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (f === "cache" || f === "node_modules" || f === "reports") continue; // reproductions are not applications
    if (statSync(p).isDirectory()) walk(p); else if (f.endsWith(".ovflow.json")) files.push(p);
  }
})(showcase);
const used = new Map(), ops = new Map(), subgraphs = new Map();
for (const f of files) {
  const w = JSON.parse(readFileSync(f, "utf8"));
  const rel = relative(showcase, f).replace(/\\/g, "/");
  const visit = (nodes) => {
    for (const n of Object.values(nodes ?? {})) {
      if (n.type) { if (!used.has(n.type)) used.set(n.type, new Set()); used.get(n.type).add(rel); }
      for (const op of ["call", "if", "for_each", "match", "repeat", "try"]) if (n[op] !== undefined) { if (!ops.has(op)) ops.set(op, new Set()); ops.get(op).add(rel); }
    }
  };
  visit(w.nodes);
  for (const [id, s] of Object.entries(w.subgraphs ?? {})) { visit(s.nodes); if (!subgraphs.has(id)) subgraphs.set(id, new Set()); subgraphs.get(id).add(rel); }
}

// status: done | partial | blocked | unavailable | not_applicable
const F = (family, feature, status, evidence, note = "") => ({ family, feature, status, evidence, note });
const features = [
  F("Acquisition & data", "Image loading (JPEG, 8-bit RGB) of real dataset images", "done", "every workflow: std.image.load on VisA JPEGs"),
  F("Acquisition & data", "Datasets (*.ovdata.json v2) with outcomes, expected labels, tags, checksums", "done", "scripts/visa.mjs subsets; datasets/outcomes.json"),
  F("Acquisition & data", "Dataset playback in the desktop editor", "done", "reports/media/hybrid-anomaly-dataset-run.png, surface-dataset-run.png (sample clicked, run completed)"),
  F("Acquisition & data", "Dataset batch: CLI `ov batch`", "done", "reports/results/batch-hybrid-pcb1-quick.json (20 classified, 0 invalid)", "no input overrides (-i) in `ov batch`: tuned parameters cannot be passed; evaluations use `ov run` per image"),
  F("Acquisition & data", "Dataset batch: MCP `run_batch`", "done", "reports/mcp-session.md step 'Run the workflow over the quick dataset'"),
  F("Acquisition & data", "Dataset batch from the desktop (Run batch)", "partial", "button visible in screenshots; not driven by the screenshot script"),
  F("Preprocessing", "Resize, crop, rotate, grayscale", "done", "multi-component, surface, identification (std.image.resize/crop/rotate/to_grayscale)"),
  F("Preprocessing", "Colour spaces (HSV, Lab colour distance)", "done", "multi-component: opencv.imgproc.colour_distance (Lab); prototype with rgb_to_hsv", "HSV channels are gray32f and no node converts gray32f to gray8, so Otsu cannot run on them"),
  F("Preprocessing", "Filtering and morphology", "done", "gaussian_blur, morphology open/close, erode, dilate (multi-component, surface)"),
  F("Segmentation", "Global thresholds (Otsu, in-range)", "done", "surface: opencv.imgproc.otsu_threshold; multi-component: opencv.core.in_range"),
  F("Segmentation", "Connected components and blob analysis", "done", "std.segment.label + std.segment.blobs in anomaly, hybrid, capsules, surface, MCP part count", "a component of 1 or 2 pixels makes std.segment.blobs fail (see the bug report)"),
  F("Segmentation", "Marker-based watershed separation of touching parts", "done", "multi-component: distance_transform → std.segment.markers → opencv.imgproc.watershed"),
  F("Segmentation", "Selection of components back into a mask", "done", "std.segment.select (capsules per-capsule mask, surface care region)"),
  F("Localisation", "Persistent shape pattern trained and saved as a resource", "done", "pcb-inspection/train_board_pattern.ovflow.json → cache/patterns/pcb1_board.ovpattern.json (std.pattern.*)"),
  F("Localisation", "Pattern search over ±180° with an outcome (found / ambiguous / none)", "done", "locate_board in pcb, hybrid, identification; orientation audit", "scores on real boards are low (0.35–0.56) though separable; the search takes 230 ms at half resolution"),
  F("Localisation", "Feature matching and registration (ORB, ratio test, similarity estimate)", "done", "pcb-inspection inspect_board: opencv ORB ×2 → std.features.match → estimate_transform; registration_rms recorded"),
  F("Localisation", "Dynamic fixtures (board frame from the pattern pose)", "done", "pcb-inspection: std.fixture.found_in from the pattern pose; find.circle and inspect.presence take the fixture and regions in the board frame"),
  F("Localisation", "Fixture-relative ROIs", "done", "pins, crystal, holes, transducers in the board frame (pcb); marking region in the board frame (identification)"),
  F("Localisation", "Alignment by image warping into a canonical frame", "done", "align_board (opencv warp_affine) in pcb, hybrid, identification"),
  F("Measurement", "Caliper-based circle and rectangle finding", "done", "pcb: std.find.circle (holes, transducers), std.find.rectangle (board outline)", "one good board's transducer was fitted with a centre far outside the board instead of failing (reports/results/pcb-measurement-spread.json)"),
  F("Measurement", "Distances between features (spacing)", "done", "pcb: transducer_spacing"),
  F("Measurement", "Measurement spread on real parts", "partial", "reports/results/pcb-measurement-spread.json: width σ 4.6 px, height σ 2.8 px over 47 good boards", "no repeated images of one board and no calibration: no repeatability study, no physical units"),
  F("Measurement", "Physical units through calibration", "unavailable", "", "VisA provides no calibration; every value is in pixels"),
  F("Inspection", "Golden-template comparison in a care region", "done", "pcb: std.inspect.golden on aligned board and reference"),
  F("Inspection", "Presence / absence checks", "done", "pcb: std.inspect.presence for pins and crystal", "the presence check did not catch anomaly 039's damaged pin"),
  F("Inspection", "Surface inspection against a local background", "done", "surface-inspection: std.inspect.surface with an eroded care mask; pixel metrics vs VisA masks"),
  F("Inspection", "Non-binary outcomes (good, manual_review, bad, unknown)", "done", "every application; datasets/outcomes.json"),
  F("Inspection", "Invalid inspection distinguished from rejected part", "done", "*.ovtest.json cases 'a missing image is an invalid inspection'"),
  F("Inspection", "Multiple structured per-component results", "done", "multi-component: per-capsule kind/status/reason/geometry lists; pcb findings list", "workflows cannot define struct types, so per-component results are parallel lists"),
  F("AI", "Neural-network inference with ONNX Runtime (CPU)", "done", "SqueezeNet features (anomaly, hybrid), PP-OCRv5 (identification)"),
  F("AI", "Model resources with checked hash, licence, preprocessing", "done", "scripts/prepare-models.mjs → *.ovmodel.json via `ov resource create`; ai.model.open with sha256"),
  F("AI", "Intermediate feature maps and tensor operations (numerical inference)", "done", "extract_features: slice, reshape, reduce, concatenate; anomaly_map: standard_score, elementwise, reduce"),
  F("AI", "Anomaly detection (PaDiM-style statistics)", "done", "anomaly-inspection on 4 categories; statistics trained by `ov resource export`"),
  F("AI", "Anomaly heat maps and regions", "done", "ai.anomaly.decode → std.draw.heatmap; regions measured as blobs (hybrid screenshot)"),
  F("AI", "OCR / identification", "done", "identification/read_board_marking: PP-OCRv5 + ai.ocr.ctc_decode on real boards; 87 of 89 read correctly up to O/0", "no text detector: the region is fixed in the board frame; no string normalisation function"),
  F("AI", "Barcode / DataMatrix identification (openvision.codes)", "unavailable", "", "no public industrial image set with codes and a compatible licence was used; not demonstrated"),
  F("AI", "AI object detection or localisation on industrial parts", "unavailable", "", "the pinned detector (SSD-MobileNet, COCO) knows no industrial classes; no fine-tuning in OpenVision"),
  F("AI", "AI semantic or instance segmentation on industrial parts", "partial", "the anomaly mask is a learned per-pixel segmentation of deviations (hybrid Dice 0.583)", "the pinned FCN (VOC) and Mask R-CNN (COCO, later than the baseline) know no industrial classes"),
  F("Hybrid", "Classical localisation → AI → classical measurement", "done", "hybrid-inspection: AUROC 0.914 vs 0.847 AI only; Dice 0.583 vs 0.215"),
  F("Hybrid", "Classical vs AI vs hybrid comparison on the same held-out images", "done", "reports/results.md"),
  F("Workflow", "Reusable functions (subgraphs) shared by applications", "done", `${[...subgraphs.keys()].length} subgraphs; align_board used in ${subgraphs.get("align_board")?.size ?? 0} workflows`, "no cross-file library: shared functions are emitted into each file by scripts/library.mjs"),
  F("Workflow", "Control flow: if / for_each with keep / call", "done", [...ops.entries()].map(([o, s]) => `${o} in ${s.size} workflows`).join(", ")),
  F("Workflow", "Expressions in bindings", "done", "outcome rules, ratios, size lookups", "no list functions beyond sum/min/max/length; no count/filter, no string replace; quantities have no .value"),
  F("Workflow", "Configuration variables", "done", "pcb: pin_regions, hole_circles, care_region", "subgraphs cannot read workflow variables: they must be passed as inputs"),
  F("Workflow", "Test suites (`ov test`)", "done", "5 suites, 15 cases: hybrid, pcb, capsules, surface, identification"),
  F("Visualisation", "Vector overlays (outlines, boxes, labels)", "done", "reports/media/capsules-overlays-viewer.png, surface-overlays-viewer.png"),
  F("Visualisation", "Raster overlays (heat maps)", "done", "reports/media/hybrid-anomaly-aligned-heatmap-viewer.png"),
  F("Visualisation", "Diagnostic plots (caliper profiles)", "partial", "reports/results/mcp-plot-probe.json: plot of a top-level std.find.circle read with plot_output", "plots of nodes inside subgraphs are not listed by run_workflow, so the PCB measurements' plots are not reachable over MCP"),
  F("Visualisation", "Frames: overlays drawn in the frame of the image shown", "done", "aligned board shown in frame 'board' with the heat map", "the status bar prints 'frame boardat (−500, −380)' (missing space)"),
  F("Tools", "CLI: run, validate, test, bench, batch, resource create/export, inspect", "done", "scripts/*.mjs call the CLI; reports/results/*"),
  F("Tools", "MCP workflow engineering (build, dry run, recover, run, inspect, benchmark, batch, save)", "done", "reports/mcp-session.md"),
  F("Tools", "Desktop editor: open, run, dataset, viewer, overlays", "done", "reports/media/*.png (real application, debug build with OpenCV and ONNX Runtime)"),
  F("Tools", "Debugger (pause, step) on a showcase workflow", "partial", "tutorials/debugging.md uses `ov run --trace debug`", "the desktop debugger was not driven by the screenshot script"),
  F("Performance", "Benchmarks (warm, cold)", "done", "reports/results/benchmarks.json"),
  F("Performance", "Memory measurements", "done", "reports/results/memory.json: peak working set per cold ov run (hybrid 172 MiB, OCR 79 MiB, PCB 42 MiB, capsules 47 MiB, surface 28 MiB)", "desktop memory not measured on showcase workflows"),
];
const doc = {
  generated_by: "scripts/coverage.mjs",
  workflows: files.map((f) => relative(showcase, f).replace(/\\/g, "/")).sort(),
  node_types_used: Object.fromEntries([...used.entries()].sort(([a], [b]) => (a < b ? -1 : 1)).map(([t, s]) => [t, [...s].sort()])),
  operations_used: Object.fromEntries([...ops.entries()].map(([o, s]) => [o, [...s].sort()])),
  subgraphs: Object.fromEntries([...subgraphs.entries()].sort().map(([id, s]) => [id, [...s].sort()])),
  counts: { workflows: files.length, node_types: used.size, extensions: new Set([...used.keys()].map((t) => t.split(".")[0])).size, subgraph_ids: subgraphs.size, features: features.length,
    by_status: features.reduce((t, f) => ((t[f.status] = (t[f.status] ?? 0) + 1), t), {}) },
  features,
};
writeFileSync(join(showcase, "reports", "feature-coverage.json"), JSON.stringify(doc, null, 2) + "\n");
const md = [
  "# Feature coverage", "",
  `Generated by \`scripts/coverage.mjs\` from the ${files.length} showcase workflow files and the feature list in the script. Machine-readable: [feature-coverage.json](feature-coverage.json).`, "",
  `${used.size} node types used (prefixes: ${[...new Set([...used.keys()].map((t) => t.split(".").slice(0, 2).join(".")))].sort().join(", ")}), ${subgraphs.size} distinct subgraphs, structured operations: ${[...ops.keys()].join(", ")}.`, "",
  `Status counts: ${Object.entries(doc.counts.by_status).map(([k, v]) => `${k} ${v}`).join(", ")}.`, "",
  "| Family | Feature | Status | Evidence | Limits found |", "| --- | --- | --- | --- | --- |",
  ...features.map((f) => `| ${f.family} | ${f.feature} | ${f.status} | ${f.evidence || "—"} | ${f.note || ""} |`),
  "", "## Node types used", "",
  "| Node type | Workflows |", "| --- | --- |",
  ...[...used.entries()].sort(([a], [b]) => (a < b ? -1 : 1)).map(([t, s]) => `| \`${t}\` | ${s.size} |`),
  "",
];
writeFileSync(join(showcase, "reports", "feature-coverage.md"), md.join("\n"));
console.log(`${files.length} workflows, ${used.size} node types, ${subgraphs.size} subgraphs; ${JSON.stringify(doc.counts.by_status)}`);
