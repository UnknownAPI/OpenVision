#!/usr/bin/env node
// Generates the anomaly-inspection workflows (Demonstration E):
//   anomaly-inspection/train_reference_statistics.ovflow.json
//   anomaly-inspection/inspect_anomalies.ovflow.json
//   anomaly-inspection/evaluate_anomalies.ovflow.json   (ground truth only here)
// One reusable function, `extract_features`, is shared by all three, so the
// statistics and the inspection see exactly the same features.
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync } from "node:fs";
import { Workflow, c, inp, k, e, list } from "./wf.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const ov = join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const dir = join(showcase, "anomaly-inspection");
mkdirSync(dir, { recursive: true });

const MODEL = "../cache/models/squeezenet_features/1.0.0/squeezenet_features.ovmodel.json";

// fire3 [1,128,111,111] is cropped to 110 and average-pooled 2×2 to the fire5 grid [1,256,55,55]
// (reshape + mean), then both are concatenated: 384 features per cell.
function featureFunction(g) {
  g.input("model", "ai.model", "The feature extractor.")
    .input("image", "core.image", "The image to describe (any size; the model resource resizes it).");
  g.column(0);
  g.node("prepare", "ai.preprocess", { model: inp("model"), image: inp("image") });
  g.node("infer", "ai.infer", { model: inp("model"), inputs: c("prepare.inputs"), backend: k("openvision.onnx") });
  g.column();
  g.node("fire3", "ai.tensor_map.get", { map: c("infer.outputs"), name: k("fire3/concat_1") });
  g.node("fire5", "ai.tensor_map.get", { map: c("infer.outputs"), name: k("fire5/concat_1") });
  g.column();
  g.node("fire3_even_rows", "std.tensor.slice", { tensor: c("fire3.tensor"), axis: k(2), start: k(0), end: k(110) });
  g.node("fire3_even", "std.tensor.slice", { tensor: c("fire3_even_rows.tensor"), axis: k(3), start: k(0), end: k(110) });
  g.node("fire3_blocks", "std.tensor.reshape", { tensor: c("fire3_even.tensor"), shape: k([1, 128, 55, 2, 55, 2]) });
  g.node("fire3_pooled", "std.tensor.reduce", { tensor: c("fire3_blocks.tensor"), reduction: k("mean"), axes: k([3, 5]) });
  g.column();
  g.node("pair", "std.list.single", { item: c("fire3_pooled.tensor") });
  g.node("pair2", "std.list.append", { list: c("pair.list"), item: c("fire5.tensor") });
  g.node("features", "std.tensor.concatenate", { tensors: c("pair2.result"), axis: k(1) });
  g.output("features", "core.tensor", "features.tensor", "[1, 384, 55, 55] features per cell.")
    .output("model_view", "core.image", "prepare.image", "What the model sees, placed in the source frame (the reference for decoded maps).");
  g.group("g_infer", "Model-specific preprocessing and inference", ["prepare", "infer"], "#3b82f6");
  g.group("g_pool", "Two scales on one 55 × 55 grid", ["fire3", "fire5", "fire3_even_rows", "fire3_even", "fire3_blocks", "fire3_pooled", "pair", "pair2", "features"], "#8b5cf6");
}

// ---------------- training ----------------
{
  const w = new Workflow(
    "Reference statistics for anomaly inspection",
    "Computes, per cell of the 55 × 55 feature grid, the mean and standard deviation of 384 frozen SqueezeNet features over known-good reference images (a PaDiM-style model with a diagonal covariance). Run it on the references profile of a category and export `mean` and `std` with `ov resource export`. The references come from the official training split only; no evaluation image is used.",
  );
  w.subgraph("extract_features", "Extract features", "Model preprocessing, inference and the pooling of two intermediate feature maps onto one grid.", featureFunction);
  w.subgraph("describe_reference", "Describe a reference image", "Loads one known-good image and extracts its features.", (g) => {
    g.input("model", "ai.model", "The feature extractor.").input("path", "core.string", "A reference image.");
    g.node("load", "std.image.load", { path: inp("path") });
    g.op("features", { call: "extract_features" }, { model: inp("model"), image: c("load.image") });
    g.output("features", "core.tensor", "features.features", "[1, 384, 55, 55]");
  });
  w.input("model_path", "core.string", "The feature extractor's model resource.", MODEL)
    .input("model_sha256", "core.string", "Pinned checksum of the model file (from `ov resource inspect`).", "")
    .input("reference_paths", list("core.string"), "Known-good images (the references profile).", []);
  w.column(0);
  w.node("model", "ai.model.open", { path: inp("model_path"), version: k("1.0.0"), sha256: inp("model_sha256") });
  w.column();
  w.op("each", { for_each: { body: "describe_reference", item: "path", max_iterations: 200 } }, { items: inp("reference_paths"), model: c("model.model") });
  w.column();
  w.node("samples", "std.tensor.stack", { tensors: c("each.features"), axis: k(0) });
  w.column();
  w.node("mean", "std.tensor.reduce", { tensor: c("samples.tensor"), reduction: k("mean"), axes: k([0]) });
  w.node("std", "std.tensor.reduce", { tensor: c("samples.tensor"), reduction: k("std_dev"), axes: k([0]) });
  w.node("count", "std.list.length", { list: inp("reference_paths") });
  w.output("mean", "core.tensor", "mean.tensor", "Per-cell feature means [1, 384, 55, 55].")
    .output("std", "core.tensor", "std.tensor", "Per-cell feature standard deviations (population) [1, 384, 55, 55].")
    .output("references", "core.int", "count.result", "How many references were used.");
  w.note("n1", "The normal distribution is built from the official TRAINING split only (references profile). Evaluation images never enter it.", 0, -160, 420);
  w.write(join(dir, "train_reference_statistics.ovflow.json"), ov);
}

// ---------------- inspection (shared by evaluation) ----------------
function inspection(w) {
  w.subgraph("extract_features", "Extract features", "Model preprocessing, inference and the pooling of two intermediate feature maps onto one grid.", featureFunction);
  w.subgraph("anomaly_map", "Anomaly map", "Mean squared standard score of the 384 features per cell: a diagonal Mahalanobis distance against the reference statistics.", (g) => {
    g.input("features", "core.tensor", "[1, 384, 55, 55]").input("mean", "core.tensor", "Reference means.")
      .input("std", "core.tensor", "Reference deviations.").input("epsilon", "core.float", "Added to every deviation.");
    g.node("z", "ai.anomaly.standard_score", { features: inp("features"), mean: inp("mean"), std: inp("std"), epsilon: inp("epsilon") });
    g.node("z2", "std.tensor.elementwise", { operation: k("multiply"), a: c("z.scores"), b: c("z.scores") });
    g.node("per_cell", "std.tensor.reduce", { tensor: c("z2.tensor"), reduction: k("mean"), axes: k([0, 1]) });
    g.output("map", "core.tensor", "per_cell.tensor", "[55, 55] mean squared z-score per cell.");
  });
  w.input("image_path", "core.string", "The image to inspect.", "")
    .input("model_path", "core.string", "The feature extractor's model resource.", MODEL)
    .input("model_sha256", "core.string", "Pinned checksum of the model file.", "")
    .input("mean_path", "core.string", "Reference means (tensor resource).", "")
    .input("std_path", "core.string", "Reference deviations (tensor resource).", "")
    .input("epsilon", "core.float", "Added to every reference deviation; keeps cells whose features never vary from dominating.", 1.0)
    .input("image_threshold", "core.float", "Image score (maximum cell value) from which the image is anomalous; chosen on the tuning profile.", 10)
    .input("review_band", "core.float", "Scores within this factor below the image threshold go to manual review (illustrative policy).", 0.85)
    .input("pixel_threshold", "core.float", "Cell value from which a cell belongs to an anomalous region.", 10)
    .input("min_region_area", "core.float", "Smallest anomalous region, in source pixels², that is reported.", 400);
  w.column(0);
  w.node("load", "std.image.load", { path: inp("image_path") });
  w.node("model", "ai.model.open", { path: inp("model_path"), version: k("1.0.0"), sha256: inp("model_sha256") });
  w.node("mean", "core.tensor.load", { path: inp("mean_path") });
  w.node("std", "core.tensor.load", { path: inp("std_path") });
  w.column();
  w.op("features", { call: "extract_features" }, { model: c("model.model"), image: c("load.image") });
  w.op("scores", { call: "anomaly_map" }, { features: c("features.features"), mean: c("mean.tensor"), std: c("std.tensor"), epsilon: inp("epsilon") });
  w.column();
  w.node("decode", "ai.anomaly.decode", {
    map: c("scores.map"), normalization: k("none"), pixel_threshold: inp("pixel_threshold"), image_threshold: inp("image_threshold"),
    image_score: k("max"), reference: c("features.model_view"),
  });
  w.node("source_pixels", "std.tensor.from_image", { image: c("load.image"), layout: k("hwc") });
  w.node("source_size", "std.tensor.shape", { tensor: c("source_pixels.tensor") });
  w.node("map_source", "std.image.resize", { image: c("decode.mask"), width: e("$source_size.shape[1]"), height: e("$source_size.shape[0]"), interpolation: k("nearest") });
  w.column();
  w.node("labels", "std.segment.label", { mask: c("map_source.image") });
  w.node("regions", "std.segment.blobs", { labels: c("labels.labels"), order: k("area_descending"), min_area: inp("min_region_area") });
  w.column();
  w.node("heatmap", "std.draw.heatmap", { field: c("decode.map"), map: k("heat"), opacity: k(0.55), auto_range: k(false), min: k(0), max: e("@image_threshold * 2.0") });
  w.node("outlines", "std.draw", { value: c("regions.blobs"), color: k("#ef4444"), label: k("anomalous region") });
  w.node("outcome", "std.value.identity", {
    value: e("if $decode.anomalous then \"bad\" else if $decode.raw_score >= @image_threshold * @review_band then \"manual_review\" else \"good\""),
  });
}
// The decoded map is on the model's 55 × 55 grid placed over the source;
// regions' areas are reported in source pixels by the blob tool through
// that placement.

{
  const w = new Workflow(
    "Anomaly inspection (frozen CNN features + reference statistics)",
    "Inspects a real VisA image with a PaDiM-style anomaly model: frozen SqueezeNet features (ONNX Runtime), per-cell standard scores against statistics computed from known-good images, a 55 × 55 anomaly map placed over the image, regions measured by the blob tools, and an illustrative outcome (good, manual_review, bad). Scores are deviations from the references, not probabilities, and an anomaly is not a confirmed defect.",
  );
  inspection(w);
  w.output("score", "core.float", "decode.raw_score", "Image score: the largest cell value (mean squared z-score).")
    .output("anomalous", "core.bool", "decode.anomalous", "Score at or above the image threshold.")
    .output("outcome", "core.string", "outcome.result", "good, manual_review or bad (illustrative policy; VisA labels only normal/anomaly).")
    .output("anomaly_map", "core.image", "decode.map", "The anomaly map (gray32f) on the model grid, placed over the image.")
    .output("anomaly_mask", "core.image", "decode.mask", "Cells at or above the pixel threshold.")
    .output("regions", list("std.blob"), "regions.blobs", "Anomalous regions with their geometry.")
    .output("region_count", "core.int", "regions.count", "Number of anomalous regions.")
    .output("heatmap", "std.drawing", "heatmap.drawing", "The map drawn over the image.")
    .output("region_outlines", "std.drawing", "outlines.drawing", "Region outlines.")
    .output("peak", "std.point2d", "decode.peak", "Where the score is highest.");
  w.write(join(dir, "inspect_anomalies.ovflow.json"), ov);
}

{
  const w = new Workflow(
    "Anomaly inspection — evaluation against ground truth",
    "The inspection of inspect_anomalies.ovflow.json, unchanged, followed by an evaluation that compares its predicted mask with the dataset's ground-truth mask. Ground truth enters only the evaluation nodes (gt_*); nothing the inspection decides depends on it. Use for metrics, never on a line.",
  );
  inspection(w);
  w.input("ground_truth_path", "core.string", "The VisA mask of this image; empty for a normal image (no defect pixels).", "");
  w.column();
  w.node("pred_source", "std.value.identity", { value: c("map_source.image") });
  w.op("gt", { if: { then: "load_truth", else: "no_truth" } }, { condition: e("@ground_truth_path != \"\""), path: inp("ground_truth_path"), like: c("load.image") });
  w.subgraph("load_truth", "Load ground truth", "The dataset's mask, binarised (VisA masks hold class ids > 0 for defects).", (g) => {
    g.input("path", "core.string", "").input("like", "core.image", "");
    g.node("mask", "std.image.load", { path: inp("path") });
    g.node("gray", "std.image.to_grayscale", { image: c("mask.image") });
    g.node("binary", "std.image.threshold", { image: c("gray.image"), threshold: k(0) });
    g.output("mask", "core.image", "binary.image", "");
  });
  w.subgraph("no_truth", "No ground truth", "A normal image: an empty mask of the image's size.", (g) => {
    g.input("path", "core.string", "").input("like", "core.image", "");
    g.node("gray", "std.image.to_grayscale", { image: inp("like") });
    g.node("empty", "std.image.threshold", { image: c("gray.image"), threshold: k(255) });
    g.output("mask", "core.image", "empty.image", "");
  });
  w.column();
  w.node("gt_and", "opencv.core.bitwise_and", { image: c("pred_source.result"), other: c("gt.mask") });
  w.node("gt_tp", "std.image.count_nonzero", { image: c("gt_and.image") });
  w.node("gt_pred", "std.image.count_nonzero", { image: c("pred_source.result") });
  w.node("gt_true", "std.image.count_nonzero", { image: c("gt.mask") });
  w.output("score", "core.float", "decode.raw_score", "Image score.")
    .output("outcome", "core.string", "outcome.result", "Outcome of the inspection.")
    .output("anomalous", "core.bool", "decode.anomalous", "Decision.")
    .output("true_positive_pixels", "core.int", "gt_tp.count", "Predicted and true defect pixels (source resolution).")
    .output("predicted_pixels", "core.int", "gt_pred.count", "Predicted defect pixels.")
    .output("truth_pixels", "core.int", "gt_true.count", "Ground-truth defect pixels.")
    .output("total_pixels", "core.int", "gt_true.total", "Pixels in the image.");
  w.write(join(dir, "evaluate_anomalies.ovflow.json"), ov);
}
console.log("anomaly workflows written to", dir);
