#!/usr/bin/env node
// Demonstration D, classical surface inspection on VisA candle and
// macaroni1 (four parts per image on a plain background):
//   surface-inspection/inspect_surface.ovflow.json
//   surface-inspection/evaluate_surface.ovflow.json  (+ pixel comparison with the VisA mask)
// Otsu segmentation of the parts, an eroded care region (edges excluded),
// std.inspect.surface (local background, bright/dark spots, scratches),
// the part count and per-part geometry, explicit rules. No learning: the
// only tuned values are the inputs, chosen on the tuning profile.
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync } from "node:fs";
import { Workflow, c, inp, k, e, list } from "./wf.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const ov = join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const dir = join(showcase, "surface-inspection");
mkdirSync(dir, { recursive: true });
const W = 750, H = 500;

function build(evaluation) {
  const w = new Workflow(evaluation ? "Classical surface inspection — evaluation against ground truth" : "Classical surface inspection (four parts on a plain background)",
    "VisA candle or macaroni1 at half resolution (750 × 500): the parts are segmented by Otsu's threshold, their edges are excluded by erosion, and the surface inside is compared with its local background (std.inspect.surface: bright and dark spots, scratches). The part count and each part's area are checked as well. Outcomes good, manual_review, bad and unknown are an illustrative policy." +
    (evaluation ? " The VisA mask enters only the gt_* nodes, for pixel metrics." : ""));
  w.input("image_path", "core.string", "", "../cache/visa/extracted/macaroni1/Data/Images/Normal/0000.JPG")
    .input("expected_parts", "core.int", "Parts per image.", 4)
    .input("min_part_area", "core.float", "px² (half resolution): smaller components are ignored as noise.", 2000)
    .input("edge_margin", "core.int", "Erosion (px) that keeps part edges out of the surface check.", 9)
    .input("background_size", "core.int", "Local background window (px).", 31)
    .input("tolerance", "core.float", "Contrast against the local background (gray levels).", 25)
    .input("min_defect_area", "core.int", "px²", 12)
    .input("review_area", "core.float", "Defect pixels from which the image is manual_review.", 40)
    .input("reject_area", "core.float", "Defect pixels from which the image is bad.", 120);
  w.column(0);
  w.node("load", "std.image.load", { path: inp("image_path") });
  w.node("small", "std.image.resize", { image: c("load.image"), width: k(W), height: k(H), interpolation: k("area") });
  w.node("gray", "std.image.to_grayscale", { image: c("small.image") });
  w.column();
  w.node("otsu", "opencv.imgproc.otsu_threshold", { image: c("gray.image") });
  w.node("filled", "opencv.imgproc.morphology", { image: c("otsu.image"), operation: k("close"), kernel_size: k(9), shape: k("ellipse") });
  w.node("labels", "std.segment.label", { mask: c("filled.image") });
  w.node("parts", "std.segment.blobs", { labels: c("labels.labels"), min_area: inp("min_part_area"), order: k("area_descending") });
  w.node("part_mask", "std.segment.select", { labels: c("labels.labels"), blobs: c("parts.blobs") });
  w.node("care", "opencv.imgproc.erode", { image: c("part_mask.mask"), kernel_size: e("@edge_margin * 2 + 1") });
  w.column();
  w.node("surface", "std.inspect.surface", { image: c("gray.image"), care: e("$care.image"), background_size: inp("background_size"), tolerance: inp("tolerance"), min_area: inp("min_defect_area") });
  w.node("defect_area", "std.value.identity", { value: e("$surface.statistics.defect_pixels") });
  w.node("outcome", "std.value.identity", { value: e(
    "if $parts.count == 0 then \"unknown\" " +
    "else if $parts.count != @expected_parts then \"bad\" " +
    "else if $defect_area.result >= @reject_area then \"bad\" " +
    "else if $defect_area.result >= @review_area then \"manual_review\" else \"good\"") });
  w.node("reason", "std.value.identity", { value: e(
    "if $parts.count == 0 then \"no part found\" else if $parts.count != @expected_parts then \"part count \" + to_string($parts.count) " +
    "else if $defect_area.result >= @review_area then \"surface\" else \"ok\"") });
  w.column();
  w.node("defect_outlines", "std.draw", { value: c("surface.defects"), color: k("#ef4444"), label: k("surface defect") });
  w.node("part_outlines", "std.draw", { value: c("parts.blobs"), color: k("#22c55e"), label: k("part") });
  w.output("outcome", "core.string", "outcome.result", "").output("reason", "core.string", "reason.result", "")
    .output("score", "core.float", "defect_area.result", "Defect pixels inside the care region (the image score).")
    .output("parts", "core.int", "parts.count", "").output("part_blobs", list("std.blob"), "parts.blobs", "")
    .output("defects", list("std.defect"), "surface.defects", "").output("statistics", "std.surface_statistics", "surface.statistics", "")
    .output("defect_mask", "core.image", "surface.mask", "").output("contrast", "core.image", "surface.contrast", "").output("care", "core.image", "care.image", "")
    .output("defect_outlines", "std.drawing", "defect_outlines.drawing", "").output("part_outlines", "std.drawing", "part_outlines.drawing", "");
  w.group("g_seg", "Parts and care region", ["otsu", "filled", "labels", "parts", "part_mask", "care"], "#22c55e");
  w.group("g_surface", "Surface against local background", ["surface", "defect_area"], "#f59e0b");
  w.group("g_rule", "Rules", ["outcome", "reason"], "#ef4444");
  if (evaluation) {
    w.input("ground_truth_path", "core.string", "VisA mask (evaluation only); empty for a normal image.", "");
    w.subgraph("load_truth", "Load ground truth", "The VisA mask at the inspection's resolution.", (g) => {
      g.input("path", "core.string", "").input("like", "core.image", "");
      g.node("mask", "std.image.load", { path: inp("path") });
      g.node("gray", "std.image.to_grayscale", { image: c("mask.image") });
      g.node("small", "std.image.resize", { image: c("gray.image"), width: k(W), height: k(H), interpolation: k("nearest") });
      g.node("binary", "std.image.threshold", { image: c("small.image"), threshold: k(0) });
      g.output("mask", "core.image", "binary.image", "");
    });
    w.subgraph("no_truth", "No ground truth", "Empty mask.", (g) => {
      g.input("path", "core.string", "").input("like", "core.image", "");
      g.node("empty", "std.image.threshold", { image: inp("like"), threshold: k(255) });
      g.output("mask", "core.image", "empty.image", "");
    });
    w.column();
    w.op("gt", { if: { then: "load_truth", else: "no_truth" } }, { condition: e("@ground_truth_path != \"\""), path: inp("ground_truth_path"), like: c("gray.image") });
    w.node("gt_and", "opencv.core.bitwise_and", { image: c("surface.mask"), other: c("gt.mask") });
    w.node("gt_tp", "std.image.count_nonzero", { image: c("gt_and.image") });
    w.node("gt_pred", "std.image.count_nonzero", { image: c("surface.mask") });
    w.node("gt_true", "std.image.count_nonzero", { image: c("gt.mask") });
    w.output("true_positive_pixels", "core.int", "gt_tp.count", "").output("predicted_pixels", "core.int", "gt_pred.count", "").output("truth_pixels", "core.int", "gt_true.count", "");
  }
  w.write(join(dir, evaluation ? "evaluate_surface.ovflow.json" : "inspect_surface.ovflow.json"), ov);
}
build(false);
build(true);
console.log("surface workflows written");
