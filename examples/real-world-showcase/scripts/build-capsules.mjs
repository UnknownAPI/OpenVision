#!/usr/bin/env node
// Demonstration B, VisA Capsules: many parts in one image.
//   multi-component/inspect_capsules.ovflow.json
// Classical segmentation (Lab colour distance from the background,
// morphology), separation of touching capsules (distance transform,
// markers, watershed), then a reusable per-capsule inspection run by
// for_each over every component: geometry (area, aspect ratio, solidity,
// oriented bounds), intensity statistics and a surface check inside the
// capsule's own mask. Each capsule gets its own typed result; the image
// outcome aggregates them.
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync } from "node:fs";
import { Workflow, c, inp, k, e, list, opt } from "./wf.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const ov = join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const dir = join(showcase, "multi-component");
mkdirSync(dir, { recursive: true });

// Defaults; scripts/evaluate.mjs --grid chooses them on the tuning profile.
const P = {
  background: "#55585c", distance_threshold: 38, seed_distance: 14,
  nominal_area: 4450, touching_ratio: 1.6, fragment_ratio: 0.5, min_solidity: 0.7, max_aspect: 2.9, min_aspect: 1.7,
  min_area_ratio: 0.6, max_area_ratio: 1.2, max_intensity_stddev: 45, surface_tolerance: 40, max_surface_area: 900,
};

const w = new Workflow("Multi-component capsule inspection",
  "VisA Capsules: every capsule in the image is segmented (Lab colour distance from the background), touching capsules are separated by a distance-transform watershed, and each capsule is inspected by the same reusable function (geometry, intensity, surface inside its own mask). Capsules the separation could not resolve are reported as touching and never judged good. Work is at half resolution (750 × 500); measurements are image-space pixels at that resolution. Per-capsule statuses and the image outcome are an illustrative policy: VisA labels only whole images.");

w.subgraph("inspect_capsule", "Inspect capsule", "One component: kind (single, touching, fragment) from its area against the nominal capsule area; for a single capsule, shape, intensity and surface checks; a status with the reason.", (g) => {
  g.input("capsule", "std.blob", "The component.").input("gray", "core.image", "Gray image (half resolution).").input("labels", "core.image", "Label image of the separation.")
    .input("nominal_area", "core.float", "px²").input("touching_ratio", "core.float", "").input("fragment_ratio", "core.float", "").input("min_area_ratio", "core.float", "").input("max_area_ratio", "core.float", "")
    .input("min_aspect", "core.float", "").input("max_aspect", "core.float", "").input("min_solidity", "core.float", "")
    .input("max_intensity_stddev", "core.float", "").input("surface_tolerance", "core.float", "").input("max_surface_area", "core.float", "px²");
  g.column(0);
  g.node("f", "std.blob.fields", { value: inp("capsule") });
  g.node("one", "std.list.single", { item: inp("capsule") });
  g.node("mask", "std.segment.select", { labels: inp("labels"), blobs: c("one.list") });
  g.column();
  g.node("gray_crop", "std.image.crop", { image: inp("gray"), rectangle: c("f.bounds") });
  g.node("mask_crop", "std.image.crop", { image: c("mask.mask"), rectangle: c("f.bounds") });
  g.node("surface", "std.inspect.surface", { image: c("gray_crop.image"), care: e("$mask_crop.image"), background_size: k(15), tolerance: inp("surface_tolerance"), min_area: k(8) });
  g.column();
  g.node("area_ratio", "std.value.identity", { value: e("$f.pixel_count / @nominal_area") });
  g.node("surface_area", "std.value.identity", { value: e("$surface.statistics.defect_pixels") });
  g.node("stddev", "std.value.identity", { value: e("$f.intensity_stddev ?? 0.0") });
  g.node("kind", "std.value.identity", { value: e(
    "if $area_ratio.result > @touching_ratio then \"touching\" else if $area_ratio.result < @fragment_ratio then \"fragment\" else \"single\"") });
  g.column();
  g.node("reason", "std.value.identity", { value: e(
    "if $kind.result != \"single\" then $kind.result " +
    "else if $area_ratio.result < @min_area_ratio then \"small\" else if $area_ratio.result > @max_area_ratio then \"large\" " +
    "else if $f.solidity < @min_solidity then \"dented outline\" " +
    "else if $f.aspect_ratio < @min_aspect or $f.aspect_ratio > @max_aspect then \"misshapen\" " +
    "else if $stddev.result > @max_intensity_stddev then \"uneven intensity\" " +
    "else if $surface_area.result > @max_surface_area then \"surface defect\" else \"ok\"") });
  g.node("status", "std.value.identity", { value: e(
    "if $reason.result == \"ok\" then \"ok\" else if $kind.result == \"single\" then \"defect\" else \"not_judged\"") });
  g.node("is_single", "std.value.identity", { value: e("if $kind.result == \"single\" then 1 else 0") });
  g.node("is_defect", "std.value.identity", { value: e("if $status.result == \"defect\" then 1 else 0") });
  g.node("is_unjudged", "std.value.identity", { value: e("if $status.result == \"not_judged\" then 1 else 0") });
  g.output("is_single", "core.int", "is_single.result", "1 for a single capsule (for counting).")
    .output("is_defect", "core.int", "is_defect.result", "").output("is_unjudged", "core.int", "is_unjudged.result", "")
    .output("kind", "core.string", "kind.result", "single, touching or fragment")
    .output("status", "core.string", "status.result", "ok, defect or not_judged")
    .output("reason", "core.string", "reason.result", "Why (first failing check).")
    .output("area", "core.int", "f.pixel_count", "px² (half resolution)")
    .output("area_ratio", "core.float", "area_ratio.result", "Area / nominal capsule area.")
    .output("aspect_ratio", "core.float", "f.aspect_ratio", "Length / width of the oriented bounds.")
    .output("solidity", "core.float", "f.solidity", "Area / convex area.")
    .output("length", "std.pixel_length", "f.height", "")
    .output("width", "std.pixel_length", "f.width", "")
    .output("orientation", "std.angle", "f.orientation", "")
    .output("centroid", "std.point2d", "f.centroid", "")
    .output("oriented_bounds", "std.rotated_rectangle", "f.oriented_bounds", "")
    .output("intensity_stddev", "core.float", "stddev.result", "")
    .output("surface_area", "core.float", "surface_area.result", "Surface-defect pixels inside the capsule (px²).")
    .output("surface_defects", list("std.defect"), "surface.defects", "In the crop's frame.");
  g.group("g_geo", "Geometry", ["f", "area_ratio", "kind"], "#0ea5e9");
  g.group("g_surface", "Surface inside the capsule's own mask", ["one", "mask", "gray_crop", "mask_crop", "surface", "surface_area"], "#f59e0b");
  g.group("g_rule", "Decision (first failing check)", ["stddev", "reason", "status"], "#ef4444");
});

w.input("image_path", "core.string", "A VisA capsules image.", "../cache/visa/extracted/capsules/Data/Images/Normal/000.JPG")
  .input("background", "core.string", "Background colour (sRGB hex).", P.background)
  .input("distance_threshold", "core.float", "Lab ΔE from the background above which a pixel belongs to a capsule.", P.distance_threshold)
  .input("seed_distance", "core.float", "Distance to the background (px) that makes a pixel a capsule core (watershed seed).", P.seed_distance)
  .input("nominal_area", "core.float", "Area of one capsule (px², half resolution), from reference images.", P.nominal_area);
for (const [id, d] of Object.entries({ touching_ratio: "Area / nominal above which a component is several touching capsules (not judged).", fragment_ratio: "Area / nominal below which a component is a fragment of a capsule the segmentation split (not judged).", min_area_ratio: "Smallest acceptable area / nominal.", max_area_ratio: "Largest acceptable area / nominal.", min_aspect: "", max_aspect: "", min_solidity: "Below: dented or broken outline.", max_intensity_stddev: "Above: discolouration or bubbles.", surface_tolerance: "Contrast against the local background (gray levels).", max_surface_area: "Surface-defect pixels per capsule before it is a defect." }))
  w.input(id, "core.float", d, P[id]);
w.input("review_unjudged", "core.bool", "Policy: an image with touching or fragmented components goes to manual review (true) or is judged on its single capsules only (false; the count of unjudged components is still reported).", true);

w.column(0);
w.node("load", "std.image.load", { path: inp("image_path") });
w.node("small", "std.image.resize", { image: c("load.image"), width: k(750), height: k(500), interpolation: k("area") });
w.node("gray", "std.image.to_grayscale", { image: c("small.image") });
w.column();
w.node("distance", "opencv.imgproc.colour_distance", { image: c("small.image"), colour: inp("background"), space: k("lab") });
w.node("smooth", "opencv.imgproc.gaussian_blur", { image: c("distance.distance"), kernel_size: k(5) });
w.node("foreground", "opencv.core.in_range", { image: c("smooth.image"), lower: inp("distance_threshold"), upper: k(1000) });
w.node("closed", "opencv.imgproc.morphology", { image: c("foreground.image"), operation: k("close"), kernel_size: k(11), shape: k("ellipse") });
w.node("opened", "opencv.imgproc.morphology", { image: c("closed.image"), operation: k("open"), kernel_size: k(7), shape: k("ellipse") });
w.column();
w.node("depth", "opencv.imgproc.distance_transform", { image: c("opened.image") });
w.node("cores", "opencv.core.in_range", { image: c("depth.image"), lower: inp("seed_distance"), upper: k(1000) });
w.node("grown", "opencv.imgproc.dilate", { image: c("opened.image"), kernel_size: k(9) });
w.node("background_mask", "opencv.core.bitwise_not", { image: c("grown.image") });
w.node("markers", "std.segment.markers", { seeds: c("cores.image"), background: e("$background_mask.image") });
w.node("separated", "opencv.imgproc.watershed", { image: c("small.image"), markers: c("markers.markers") });
w.column();
w.node("components", "std.segment.blobs", { labels: c("separated.labels"), intensity: e("$gray.image"), min_area: k(500), max_area: k(100000), order: k("area_descending") });
w.op("capsules", { for_each: { body: "inspect_capsule", item: "capsule", max_iterations: 64 } }, {
  items: c("components.blobs"), gray: c("gray.image"), labels: c("separated.labels"), nominal_area: inp("nominal_area"), touching_ratio: inp("touching_ratio"), fragment_ratio: inp("fragment_ratio"),
  min_area_ratio: inp("min_area_ratio"), max_area_ratio: inp("max_area_ratio"), min_aspect: inp("min_aspect"), max_aspect: inp("max_aspect"),
  min_solidity: inp("min_solidity"), max_intensity_stddev: inp("max_intensity_stddev"), surface_tolerance: inp("surface_tolerance"), max_surface_area: inp("max_surface_area"),
});
w.column();
w.node("singles", "std.value.identity", { value: e("sum($capsules.is_single)") });
w.node("defects", "std.value.identity", { value: e("sum($capsules.is_defect)") });
w.node("unjudged", "std.value.identity", { value: e("sum($capsules.is_unjudged)") });
w.node("estimated", "std.value.identity", { value: e("round(sum($capsules.area) / @nominal_area)") });
w.node("outcome", "std.value.identity", { value: e(
  "if $components.count == 0 then \"unknown\" else if $defects.result > 0 then \"bad\" else if $unjudged.result > 0 and @review_unjudged then \"manual_review\" else \"good\"") });
w.column();
w.node("outlines", "std.draw", { value: c("components.blobs"), color: k("#22c55e"), label: k("capsule") });
w.node("boxes", "std.draw", { value: c("capsules.oriented_bounds"), color: k("#eab308"), label: k("oriented bounds") });
w.output("outcome", "core.string", "outcome.result", "good, manual_review (touching capsules not judged), bad (a defective capsule) or unknown (nothing found).")
  .output("components", "core.int", "components.count", "Separated components.")
  .output("single_capsules", "core.int", "singles.result", "")
  .output("estimated_capsules", "core.int", "estimated.result", "Total area / nominal area (counts capsules the separation merged).")
  .output("defective_capsules", "core.int", "defects.result", "")
  .output("not_judged", "core.int", "unjudged.result", "")
  .output("kinds", list("core.string"), "capsules.kind", "Per capsule, largest first.")
  .output("statuses", list("core.string"), "capsules.status", "")
  .output("reasons", list("core.string"), "capsules.reason", "")
  .output("areas", list("core.int"), "capsules.area", "")
  .output("aspect_ratios", list("core.float"), "capsules.aspect_ratio", "")
  .output("solidities", list("core.float"), "capsules.solidity", "")
  .output("intensity_stddevs", list("core.float"), "capsules.intensity_stddev", "")
  .output("surface_areas", list("core.float"), "capsules.surface_area", "")
  .output("blobs", list("std.blob"), "components.blobs", "")
  .output("labels", "core.image", "separated.labels", "")
  .output("foreground", "core.image", "opened.image", "")
  .output("capsule_outlines", "std.drawing", "outlines.drawing", "")
  .output("capsule_bounds", "std.drawing", "boxes.drawing", "");
w.group("g_segment", "Segmentation (colour distance, morphology)", ["distance", "smooth", "foreground", "closed", "opened"], "#22c55e");
w.group("g_separate", "Separate touching capsules (watershed)", ["depth", "cores", "grown", "background_mask", "markers", "separated"], "#0ea5e9");
w.group("g_each", "Per-capsule inspection (reusable function)", ["components", "capsules"], "#a855f7");
w.group("g_result", "Aggregate", ["singles", "defects", "unjudged", "estimated", "outcome"], "#ef4444");
w.note("n1", "Each capsule is inspected by the same function (inspect_capsule) through for_each; results stay per capsule (lists, largest first). Touching capsules are reported, not guessed.", 0, -220, 420);
w.write(join(dir, "inspect_capsules.ovflow.json"), ov);
console.log("capsule workflow written");
