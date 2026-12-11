#!/usr/bin/env node
// Demonstration F, hybrid workflow for VisA PCB1:
//   hybrid-inspection/train_aligned_statistics.ovflow.json
//   hybrid-inspection/inspect_hybrid.ovflow.json
// Classical localisation (persistent pattern, ±180°) and alignment into the
// board frame, then the frozen-CNN anomaly map on the aligned board, then
// classical region measurement in the board frame and explicit decision
// rules. The reference statistics are computed from aligned references too.
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync } from "node:fs";
import { Workflow, c, inp, k, e, list, opt } from "./wf.mjs";
import { locateBoard, alignBoard, extractFeatures, anomalyMap, measureRegions } from "./library.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const ov = join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const dir = join(showcase, "hybrid-inspection");
mkdirSync(dir, { recursive: true });
const MODEL = "../cache/models/squeezenet_features/1.0.0/squeezenet_features.ovmodel.json";
const PATTERN = "../cache/patterns/pcb1_board.ovpattern.json";

{
  const w = new Workflow("Aligned reference statistics (hybrid)",
    "Per-cell feature statistics of known-good PCB1 boards after classical alignment into the board frame: every reference is localised by the board pattern and warped upright before the frozen SqueezeNet features are taken. A reference that cannot be localised is skipped (for_each keep), not guessed. Training split only.");
  locateBoard(w); alignBoard(w); extractFeatures(w);
  w.subgraph("aligned_features", "Aligned features", "Align, extract.", (g) => {
    g.input("model", "ai.model", "").input("image", "core.image", "").input("pose", "std.transform2d", "");
    g.op("aligned", { call: "align_board" }, { image: inp("image"), pose: inp("pose") });
    g.op("features", { call: "extract_features" }, { model: inp("model"), image: c("aligned.aligned") });
    g.output("features", "core.tensor", "features.features", "");
  });
  w.subgraph("no_features", "Skipped reference", "A reference that cannot be localised is skipped (placeholder, never kept).", (g) => {
    g.input("model", "ai.model", "").input("image", "core.image", "").input("pose", "std.transform2d", "");
    g.node("zeros", "std.tensor.full", { shape: k([1, 384, 55, 55]) });
    g.output("features", "core.tensor", "zeros.tensor", "");
  });
  w.subgraph("describe_reference", "Describe an aligned reference", "Load, localise, align, extract; found is false for a reference that cannot be localised.", (g) => {
    g.input("model", "ai.model", "").input("pattern", "std.pattern_model", "").input("path", "core.string", "");
    g.node("load", "std.image.load", { path: inp("path") });
    g.node("gray", "std.image.to_grayscale", { image: c("load.image") });
    g.op("locate", { call: "locate_board" }, { image: c("gray.image"), model: inp("pattern"), min_score: k(0.3) });
    g.node("pose", "std.optional.unwrap_or", { optional: c("locate.pose"), fallback: k({ from: "board", to: "image", x: 0, y: 0, angle: { unit: "deg", value: 0 }, scale: 1 }) });
    g.op("features", { if: { then: "aligned_features", else: "no_features" } }, { condition: c("locate.found"), model: inp("model"), image: c("load.image"), pose: c("pose.value") });
    g.output("features", "core.tensor", "features.features", "").output("found", "core.bool", "locate.found", "");
  });
  w.input("model_path", "core.string", "", MODEL).input("model_sha256", "core.string", "", "")
    .input("pattern_path", "core.string", "", PATTERN).input("reference_paths", list("core.string"), "Known-good images (references profile).", []);
  w.node("model", "ai.model.open", { path: inp("model_path"), version: k("1.0.0"), sha256: inp("model_sha256") });
  w.node("pattern", "std.pattern.load", { path: inp("pattern_path") });
  w.column();
  w.op("each", { for_each: { body: "describe_reference", item: "path", max_iterations: 200, keep: "found" } }, { items: inp("reference_paths"), model: c("model.model"), pattern: c("pattern.model") });
  w.column();
  w.node("samples", "std.tensor.stack", { tensors: c("each.features"), axis: k(0) });
  w.node("mean", "std.tensor.reduce", { tensor: c("samples.tensor"), reduction: k("mean"), axes: k([0]) });
  w.node("std", "std.tensor.reduce", { tensor: c("samples.tensor"), reduction: k("std_dev"), axes: k([0]) });
  w.output("mean", "core.tensor", "mean.tensor", "").output("std", "core.tensor", "std.tensor", "");
  w.write(join(dir, "train_aligned_statistics.ovflow.json"), ov);
}

function hybrid(w, evaluation) {
  locateBoard(w); alignBoard(w); extractFeatures(w); anomalyMap(w);
  const common = (g) => g.input("color", "core.image", "").input("pose", "std.transform2d", "").input("model", "ai.model", "")
    .input("mean", "core.tensor", "").input("std", "core.tensor", "").input("epsilon", "core.float", "")
    .input("image_threshold", "core.float", "").input("pixel_threshold", "core.float", "").input("min_region_area", "core.float", "")
    .input("review_band", "core.float", "").input("max_review_area", "core.float", "");
  w.subgraph("inspect_aligned", "Inspect aligned board", "AI anomaly map on the canonical board, classical measurement of its regions, explicit rules.", (g) => {
    common(g);
    g.column(0);
    g.op("aligned", { call: "align_board" }, { image: inp("color"), pose: inp("pose") });
    g.op("features", { call: "extract_features" }, { model: inp("model"), image: c("aligned.aligned") });
    g.op("scores", { call: "anomaly_map" }, { features: c("features.features"), mean: inp("mean"), std: inp("std"), epsilon: inp("epsilon") });
    g.column();
    g.node("decode", "ai.anomaly.decode", { map: c("scores.map"), normalization: k("none"), pixel_threshold: inp("pixel_threshold"), image_threshold: inp("image_threshold"), image_score: k("max"), reference: c("features.model_view") });
    g.column();
    measureRegions(g, c("decode.mask"), c("aligned.aligned"), inp("min_region_area"));
    g.column();
    g.node("largest", "std.value.identity", { value: e("if $regions.count > 0 then $regions.blobs[0].pixel_count else 0") });
    g.node("outcome", "std.value.identity", { value: e(
      "if $decode.anomalous and $largest.result >= @max_review_area then \"bad\" " +
      "else if $decode.anomalous then \"manual_review\" " +
      "else if $decode.raw_score >= @image_threshold * @review_band then \"manual_review\" else \"good\"") });
    g.output("outcome", "core.string", "outcome.result", "").output("score", "core.float", "decode.raw_score", "").output("anomalous", "core.bool", "decode.anomalous", "")
      .output("regions", list("std.blob"), "regions.blobs", "Anomalous regions, board frame.").output("largest_region", "core.int", "largest.result", "px")
      .output("anomaly_map", "core.image", "decode.map", "").output("aligned", "core.image", "aligned.aligned", "")
      .output("mask", "core.image", "mask_full.image", "Anomalous pixels at the aligned board's resolution.");
  });
  w.subgraph("not_localized", "Board not localised", "Nothing can be judged: unknown (valid), score −1, empty board-frame mask and map.", (g) => {
    g.input("color", "core.image", "").input("pose", "std.transform2d", "");
    g.node("outcome", "std.value.identity", { value: k("unknown") });
    g.node("score", "std.value.identity", { value: k(-1.0) });
    g.node("zero", "std.value.identity", { value: k(0) });
    g.node("flag", "std.value.identity", { value: k(true) });
    g.node("regions", "std.list.empty", {}, { type_args: { t: "std.blob" } });
    g.node("image", "std.value.identity", { value: inp("color") });
    g.node("gray", "std.image.to_grayscale", { image: inp("color") });
    g.op("frame", { call: "align_board" }, { image: c("gray.image"), pose: inp("pose") });
    g.node("empty", "std.image.threshold", { image: c("frame.aligned"), threshold: k(255) });
    g.output("outcome", "core.string", "outcome.result", "").output("score", "core.float", "score.result", "").output("anomalous", "core.bool", "flag.result", "Not localised: never accepted.")
      .output("regions", list("std.blob"), "regions.list", "").output("largest_region", "core.int", "zero.result", "")
      .output("anomaly_map", "core.image", "empty.image", "").output("aligned", "core.image", "image.result", "").output("mask", "core.image", "empty.image", "");
  });
  w.input("image_path", "core.string", "", "").input("model_path", "core.string", "", MODEL).input("model_sha256", "core.string", "", "")
    .input("pattern_path", "core.string", "", PATTERN).input("mean_path", "core.string", "", "../cache/statistics/pcb1-aligned/mean.ovtensor.json")
    .input("std_path", "core.string", "", "../cache/statistics/pcb1-aligned/std.ovtensor.json")
    .input("min_score", "core.float", "Pattern score for a localisation.", 0.3)
    .input("epsilon", "core.float", "Added to every deviation (20: chosen on the tuning profile).", 20).input("image_threshold", "core.float", "Chosen on the tuning profile (max F1).", 1.69)
    .input("pixel_threshold", "core.float", "Chosen on the tuning profile (max Dice).", 0.84).input("min_region_area", "core.float", "px² in the board frame", 400)
    .input("review_band", "core.float", "Scores within this factor below the threshold: manual review.", 0.85)
    .input("max_review_area", "core.float", "Anomalous with a largest region below this (px²): manual review rather than bad.", 1500);
  w.column(0);
  w.node("load", "std.image.load", { path: inp("image_path") });
  w.node("gray", "std.image.to_grayscale", { image: c("load.image") });
  w.node("pattern", "std.pattern.load", { path: inp("pattern_path") });
  w.node("model", "ai.model.open", { path: inp("model_path"), version: k("1.0.0"), sha256: inp("model_sha256") });
  w.node("mean", "core.tensor.load", { path: inp("mean_path") });
  w.node("std", "core.tensor.load", { path: inp("std_path") });
  w.column();
  w.op("locate", { call: "locate_board" }, { image: c("gray.image"), model: c("pattern.model"), min_score: inp("min_score") });
  w.node("pose", "std.optional.unwrap_or", { optional: c("locate.pose"), fallback: k({ from: "board", to: "image", x: 0, y: 0, angle: { unit: "deg", value: 0 }, scale: 1 }) });
  w.column();
  w.op("inspect", { if: { then: "inspect_aligned", else: "not_localized" } }, {
    condition: c("locate.found"), color: c("load.image"), pose: c("pose.value"), model: c("model.model"), mean: c("mean.tensor"), std: c("std.tensor"),
    epsilon: inp("epsilon"), image_threshold: inp("image_threshold"), pixel_threshold: inp("pixel_threshold"), min_region_area: inp("min_region_area"),
    review_band: inp("review_band"), max_review_area: inp("max_review_area"),
  });
  w.column();
  w.node("heatmap", "std.draw.heatmap", { field: c("inspect.anomaly_map"), map: k("heat"), opacity: k(0.55), auto_range: k(false), min: k(0), max: e("@image_threshold * 2.0") });
  w.node("outlines", "std.draw", { value: c("inspect.regions"), color: k("#ef4444"), label: k("anomalous region") });
  w.output("outcome", "core.string", "inspect.outcome", "good, manual_review, bad or unknown (illustrative).")
    .output("score", "core.float", "inspect.score", "Image anomaly score (−1: not localised).")
    .output("anomalous", "core.bool", "inspect.anomalous", "Score above the image threshold, or not localised.")
    .output("localized", "core.bool", "locate.found", "")
    .output("match", opt("std.pattern_match"), "locate.best", "")
    .output("regions", list("std.blob"), "inspect.regions", "Regions in the board frame with area, size, orientation.")
    .output("largest_region", "core.int", "inspect.largest_region", "px")
    .output("aligned_board", "core.image", "inspect.aligned", "")
    .output("anomaly_map", "core.image", "inspect.anomaly_map", "")
    .output("heatmap", "std.drawing", "heatmap.drawing", "").output("region_outlines", "std.drawing", "outlines.drawing", "");
  w.group("g_classical", "Classical localisation", ["gray", "pattern", "locate", "pose"], "#0ea5e9");
  w.group("g_ai", "AI anomaly + classical measurement (only when localised)", ["inspect"], "#a855f7");
  w.note("n1", "Hybrid: the pattern pose makes every board upright before the CNN sees it, so the per-cell statistics compare like with like. Orientation is not an anomaly here.", 0, -220, 420);
  if (evaluation) {
    w.input("ground_truth_path", "core.string", "VisA mask (evaluation only); empty for a normal image.", "");
    w.column();
    w.op("gt", { if: { then: "load_truth", else: "no_truth" } }, { condition: e("@ground_truth_path != \"\" and $locate.found"), path: inp("ground_truth_path"), pose: c("pose.value"), like: c("load.image") });
    w.subgraph("load_truth", "Load ground truth (aligned)", "The VisA mask warped into the board frame like the image, for comparison only.", (g) => {
      g.input("path", "core.string", "").input("pose", "std.transform2d", "").input("like", "core.image", "");
      g.node("mask", "std.image.load", { path: inp("path") });
      g.node("gray", "std.image.to_grayscale", { image: c("mask.image") });
      g.node("binary", "std.image.threshold", { image: c("gray.image"), threshold: k(0) });
      g.op("aligned", { call: "align_board" }, { image: c("binary.image"), pose: inp("pose") });
      g.node("again", "std.image.threshold", { image: c("aligned.aligned"), threshold: k(127) });
      g.output("mask", "core.image", "again.image", "");
    });
    w.subgraph("no_truth", "No ground truth", "Empty mask of the aligned size.", (g) => {
      g.input("path", "core.string", "").input("pose", "std.transform2d", "").input("like", "core.image", "");
      g.node("gray", "std.image.to_grayscale", { image: inp("like") });
      g.op("aligned", { call: "align_board" }, { image: c("gray.image"), pose: inp("pose") });
      g.node("empty", "std.image.threshold", { image: c("aligned.aligned"), threshold: k(255) });
      g.output("mask", "core.image", "empty.image", "");
    });
    w.node("gt_and", "opencv.core.bitwise_and", { image: c("inspect.mask"), other: c("gt.mask") });
    w.node("gt_tp", "std.image.count_nonzero", { image: c("gt_and.image") });
    w.node("gt_pred", "std.image.count_nonzero", { image: c("inspect.mask") });
    w.node("gt_true", "std.image.count_nonzero", { image: c("gt.mask") });
    w.output("true_positive_pixels", "core.int", "gt_tp.count", "").output("predicted_pixels", "core.int", "gt_pred.count", "").output("truth_pixels", "core.int", "gt_true.count", "");
  }
}

{
  const w = new Workflow("Hybrid PCB inspection — classical alignment + AI anomaly + classical measurement",
    "VisA PCB1: the board is localised by a persistent shape pattern over ±180° and warped upright into its own frame; frozen SqueezeNet features of the aligned board are compared per cell with statistics of aligned known-good boards; the anomaly mask's regions are measured by the blob tools in the board frame, and explicit rules decide (good, manual_review, bad, or unknown when the board is not localised). Not a confirmed defect classifier: an anomaly is a deviation from the references.");
  hybrid(w, false);
  w.write(join(dir, "inspect_hybrid.ovflow.json"), ov);
}
{
  const w = new Workflow("Hybrid PCB inspection — evaluation against ground truth",
    "The hybrid inspection unchanged, plus a comparison of its mask with the VisA mask warped into the same board frame. Ground truth enters only the gt_* nodes.");
  hybrid(w, true);
  w.write(join(dir, "evaluate_hybrid.ovflow.json"), ov);
}
console.log("hybrid workflows written");
