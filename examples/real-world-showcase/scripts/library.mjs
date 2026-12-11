// The showcase's reusable inspection functions: each adds one subgraph to
// a workflow, so the same function appears identically in every
// application that uses it (OpenVision subgraphs are per workflow file;
// there is no shared function package yet — see the platform assessment).
import { c, inp, k, e, list, opt } from "./wf.mjs";

export const SMALL = { width: 702, height: 535 };
export const ALIGNED = { width: 1000, height: 640, x: -500, y: -380 };

// LocateBoard: pattern search at half resolution over ±180°.
export function locateBoard(w) {
  w.subgraph("locate_board", "Locate board", "Finds the board pattern at half resolution over ±180°; a pose only for one clear match.", (g) => {
    g.input("image", "core.image", "Gray image.").input("model", "std.pattern_model", "The board pattern.").input("min_score", "core.float", "");
    g.node("small", "std.image.resize", { image: inp("image"), width: k(SMALL.width), height: k(SMALL.height), interpolation: k("area") });
    g.node("find", "std.pattern.find_shape", { image: c("small.image"), model: inp("model"), min_angle: k(-180), max_angle: k(180), min_score: inp("min_score"), max_features: k(256) });
    g.output("found", "core.bool", "find.found", "").output("pose", opt("std.transform2d"), "find.pose", "Board frame → image frame.")
      .output("best", opt("std.pattern_match"), "find.best", "").output("outcome", "std.match_outcome", "find.outcome", "");
  });
}

// AlignBoard: resample into the board frame (canonical orientation).
export function alignBoard(w) {
  w.subgraph("align_board", "Align board", "Resamples an image into the board frame through the inverse of the board's pose: every board looks the same way up.", (g) => {
    g.input("image", "core.image", "").input("pose", "std.transform2d", "Board → image.");
    g.node("inverse", "std.transform.invert", { transform: inp("pose") });
    g.node("affine", "std.affine2d.from_transform", { transform: c("inverse.inverse") });
    g.node("warp", "opencv.imgproc.warp_affine", { image: inp("image"), transform: c("affine.affine"), width: k(ALIGNED.width), height: k(ALIGNED.height), origin_x: k(ALIGNED.x), origin_y: k(ALIGNED.y), pixel_size: k(1), interpolation: k("linear") });
    g.output("aligned", "core.image", "warp.image", "The board in its own frame.");
  });
}

// ExtractFeatures: fire3 (cropped to 110 and pooled 2×2) and fire5 on one
// 55 × 55 grid: 384 features per cell.
export function extractFeatures(w) {
  w.subgraph("extract_features", "Extract features", "Model preprocessing, inference and the pooling of two intermediate feature maps onto one 55 × 55 grid.", (g) => {
    g.input("model", "ai.model", "The feature extractor.").input("image", "core.image", "The image to describe (any size; the model resource resizes it).");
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
      .output("model_view", "core.image", "prepare.image", "What the model sees, placed in the source frame.");
    g.group("g_infer", "Model-specific preprocessing and inference", ["prepare", "infer"], "#3b82f6");
    g.group("g_pool", "Two scales on one grid", ["fire3", "fire5", "fire3_even_rows", "fire3_even", "fire3_blocks", "fire3_pooled", "pair", "pair2", "features"], "#8b5cf6");
  });
}

// AnomalyMap: diagonal Mahalanobis distance per cell.
export function anomalyMap(w) {
  w.subgraph("anomaly_map", "Anomaly map", "Mean squared standard score of the 384 features per cell: a diagonal Mahalanobis distance against the reference statistics.", (g) => {
    g.input("features", "core.tensor", "[1, 384, 55, 55]").input("mean", "core.tensor", "Reference means.")
      .input("std", "core.tensor", "Reference deviations.").input("epsilon", "core.float", "Added to every deviation.");
    g.node("z", "ai.anomaly.standard_score", { features: inp("features"), mean: inp("mean"), std: inp("std"), epsilon: inp("epsilon") });
    g.node("z2", "std.tensor.elementwise", { operation: k("multiply"), a: c("z.scores"), b: c("z.scores") });
    g.node("per_cell", "std.tensor.reduce", { tensor: c("z2.tensor"), reduction: k("mean"), axes: k([0, 1]) });
    g.output("map", "core.tensor", "per_cell.tensor", "[55, 55] mean squared z-score per cell.");
  });
}

// ImageSize: no standard node reports an image's size; a tensor view does.
export function imageSize(g, id, image) {
  g.node(`${id}_pixels`, "std.tensor.from_image", { image, layout: k("hwc") });
  g.node(id, "std.tensor.shape", { tensor: c(`${id}_pixels.tensor`) });
  return { width: e(`$${id}.shape[1]`), height: e(`$${id}.shape[0]`) };
}

// MeasureRegions: an anomaly mask (model grid) at the resolution of the
// image it is placed on, labelled and measured by the blob tools.
export function measureRegions(g, mask, like, minArea) {
  const size = imageSize(g, "mask_size", like);
  g.node("mask_full", "std.image.resize", { image: mask, width: size.width, height: size.height, interpolation: k("nearest") });
  g.node("labels", "std.segment.label", { mask: c("mask_full.image") });
  g.node("regions", "std.segment.blobs", { labels: c("labels.labels"), order: k("area_descending"), min_area: minArea });
}
