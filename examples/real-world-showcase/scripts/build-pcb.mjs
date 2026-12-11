#!/usr/bin/env node
// Generates the PCB demonstrations (A: inspection, C: geometry, I: assembly)
// for VisA PCB1 (an HC-SR04 ultrasonic module):
//   pcb-inspection/train_board_pattern.ovflow.json  (pattern resource, once)
//   pcb-inspection/inspect_pcb.ovflow.json          (the inspection)
// All coordinates of the inspected features are in the board frame: the
// pattern's frame, origin at the board's centre in the reference image,
// x to the right of the reference board, y down. They were measured once
// on the reference image (a known-good training image), never taken from
// an annotation.
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync } from "node:fs";
import { Workflow, c, inp, k, e, v, list, opt } from "./wf.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const ov = join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const dir = join(showcase, "pcb-inspection");
mkdirSync(dir, { recursive: true });

const REF = "../cache/visa/extracted/pcb1/Data/Images/Normal/0083.JPG"; // first image of the references profile
const PATTERN = "../cache/patterns/pcb1_board.ovpattern.json";
const SMALL = { width: 702, height: 535 }; // half resolution for localisation
const BOARD = { width: 957, height: 424 };
const ALIGNED = { width: 1000, height: 640, x: -500, y: -380 }; // board frame grid, pins included
const pt = (x, y) => ({ x, y, frame: "board" });
const deg = (a) => ({ unit: "deg", value: a });
const rr = (x, y, w, h, a = 0) => ({ center: pt(x, y), width: w, height: h, angle: deg(a) });

// ---------------- pattern training (persistent resource) ----------------
{
  const w = new Workflow("Train the board pattern",
    "Prepares the shape-based pattern model of the HC-SR04 board from one known-good reference image (VisA PCB1, training split) at half resolution, in frame `board` with its origin at the board's centre. Save it once with `ov pattern save … --output model`; the inspection loads it.");
  w.input("reference_path", "core.string", "A known-good image.", REF);
  w.node("load", "std.image.load", { path: inp("reference_path"), frame: k("reference") });
  w.node("gray", "std.image.to_grayscale", { image: c("load.image") });
  w.node("small", "std.image.resize", { image: c("gray.image"), width: k(SMALL.width), height: k(SMALL.height), interpolation: k("area") });
  w.column();
  w.node("train", "std.pattern.train", {
    image: c("small.image"), region: k({ center: { x: 656.5, y: 530, frame: "reference" }, width: 950, height: 420 }),
    name: k("hc-sr04 board"), frame: k("board"), version: k(1),
  });
  w.output("model", "std.pattern_model", "train.model", "The board pattern (frame `board`).");
  w.write(join(dir, "train_board_pattern.ovflow.json"), ov);
}

// ---------------- inspection ----------------
const w = new Workflow("PCB inspection — HC-SR04 module (VisA PCB1)",
  "Real-image PCB inspection: localisation with a persistent shape-based pattern over the full rotation range (the dataset holds boards in two orientations), a dynamic fixture, a canonical board image by warping into the board frame, residual registration by ORB feature matching, golden-image comparison against a known-good board, assembly checks (four header pins, crystal, two transducers, four mounting holes) in fixture-relative regions, board geometry by Find Rectangle and Find Circle, and an illustrative non-binary outcome. Detailed inspection runs only when the board is localised; otherwise the outcome is unknown, never a failed run.");

w.input("image_path", "core.string", "The image to inspect.", "../cache/visa/extracted/pcb1/Data/Images/Normal/0000.JPG")
  .input("reference_path", "core.string", "A known-good image (references profile).", REF)
  .input("pattern_path", "core.string", "The board pattern resource (train_board_pattern + ov pattern save).", PATTERN)
  .input("min_score", "core.float", "Minimum pattern score for a localisation.", 0.3)
  .input("golden_tolerance", "core.float", "Gray-level deviation from the aligned reference that counts as a difference (chosen on the tuning profile).", 90)
  .input("min_defect_area", "core.int", "Smallest difference region, in pixels, that is a finding (chosen on the tuning profile).", 1200)
  .input("review_area", "core.float", "Difference regions below this area (px²) are sent to manual review rather than rejected (illustrative policy).", 2500)
  .input("pin_min_intensity", "core.float", "Mean gray level from which a header pin's region counts as occupied.", 105);

w.variable("pin_regions", "Header pin regions", list("std.rotated_rectangle"),
  [rr(-81, -292, 22, 96), rr(-31, -292, 22, 96), rr(21, -292, 22, 96), rr(73, -292, 22, 96)],
  "The four pins above the board, in the board frame.");
w.variable("crystal_region", "Crystal region", list("std.rotated_rectangle"), [rr(-6, 158, 180, 56)], "The crystal can, in the board frame.");
w.variable("hole_circles", "Mounting holes", list("std.circle"),
  [{ center: pt(-443, -178), radius: 12 }, { center: pt(446, -181), radius: 12 }, { center: pt(-443, 180), radius: 12 }, { center: pt(447, 178), radius: 12 }],
  "Expected mounting holes, in the board frame.");
w.variable("transducer_left", "Left transducer", "std.circle", { center: pt(-276, 60), radius: 172 }, "Expected outer ring of the left transducer.");
w.variable("transducer_right", "Right transducer", "std.circle", { center: pt(285, 55), radius: 172 }, "Expected outer ring of the right transducer.");
w.variable("board_outline", "Board outline", "std.rotated_rectangle", rr(0, 0, BOARD.width, BOARD.height), "The expected board, in the board frame.");
const disk = (cx, cy, r, n = 48) => ({ vertices: Array.from({ length: n }, (_, i) => pt(+(cx + r * Math.cos((2 * Math.PI * i) / n)).toFixed(1), +Math.max(-202, Math.min(202, cy + r * Math.sin((2 * Math.PI * i) / n))).toFixed(1))) });
w.variable("care_region", "Compared area", "std.region",
  { frame: "board", contours: [
    { vertices: [pt(-470, -203), pt(470, -203), pt(470, 203), pt(-470, 203)] },
    disk(-276, 40, 195), disk(285, 35, 195),             // transducers: 3D, specular, excluded (even-odd holes)
    { vertices: [pt(-105, -370), pt(100, -370), pt(100, -218), pt(-105, -218)] }, // header pins above the board
  ] },
  "What the golden comparison looks at, in the aligned board frame: the board without the two transducers (their 3-D rings and meshes change with the viewpoint), plus the header pins. Even-odd rule.");

// LocateBoard
w.subgraph("locate_board", "Locate board", "Finds the board pattern at half resolution over ±180°; a pose only for one clear match.", (g) => {
  g.input("image", "core.image", "Gray image.").input("model", "std.pattern_model", "The board pattern.").input("min_score", "core.float", "");
  g.node("small", "std.image.resize", { image: inp("image"), width: k(SMALL.width), height: k(SMALL.height), interpolation: k("area") });
  g.node("find", "std.pattern.find_shape", { image: c("small.image"), model: inp("model"), min_angle: k(-180), max_angle: k(180), min_score: inp("min_score"), max_features: k(256) });
  g.output("found", "core.bool", "find.found", "").output("pose", opt("std.transform2d"), "find.pose", "Board frame → image frame.")
    .output("best", opt("std.pattern_match"), "find.best", "").output("outcome", "std.match_outcome", "find.outcome", "");
});

// AlignBoard
w.subgraph("align_board", "Align board", "Resamples an image into the board frame through the inverse of the board's pose: every board looks the same way up.", (g) => {
  g.input("image", "core.image", "").input("pose", "std.transform2d", "Board → image.");
  g.node("inverse", "std.transform.invert", { transform: inp("pose") });
  g.node("affine", "std.affine2d.from_transform", { transform: c("inverse.inverse") });
  g.node("warp", "opencv.imgproc.warp_affine", { image: inp("image"), transform: c("affine.affine"), width: k(ALIGNED.width), height: k(ALIGNED.height), origin_x: k(ALIGNED.x), origin_y: k(ALIGNED.y), pixel_size: k(1), interpolation: k("linear") });
  g.output("aligned", "core.image", "warp.image", "The board in its own frame.");
});

// InspectHole (for each)
w.subgraph("inspect_hole", "Inspect hole", "Fits one mounting hole through the fixture and measures its diameter.", (g) => {
  g.input("hole", "std.circle", "Expected hole (board frame).").input("image", "core.image", "").input("fixture", "std.fixture", "");
  g.node("find", "std.find.circle", { image: inp("image"), region: inp("hole"), fixture: e("$fixture_value.result"), calipers: k(16), search_length: k(14), transition: k("dark_to_light"), direction: k("outward"), min_contrast: k(12), inlier_distance: k(1.5) });
  g.node("fixture_value", "std.value.identity", { value: inp("fixture") });
  g.node("circle_value", "std.optional.unwrap_or", { optional: c("find.circle"), fallback: k({ center: { x: 0, y: 0, frame: "image" }, radius: 0 }) });
    g.node("circle_fields", "std.circle.fields", { value: c("circle_value.value") });
    g.node("diameter", "std.value.identity", { value: e("if $find.valid then $circle_fields.radius * 2.0 else -1.0") });
  g.output("found", "core.bool", "find.valid", "").output("diameter", "core.float", "diameter.result", "Diameter in pixels; −1 when not fitted (never a plausible 0).")
    .output("circle", opt("std.circle"), "find.circle", "").output("points", list("std.point2d"), "find.inliers", "");
});

// Detailed inspection (runs only when localised)
const inspectOutputs = (g) => g
  .output("outcome", "core.string", "outcome.result", "good, manual_review, bad (illustrative).")
  .output("findings", list("core.string"), "findings.result", "Why.")
  .output("pins_present", "core.int", "pins.present", "")
  .output("holes_found", "core.int", "holes_found.result", "Mounting holes fitted (of 4).").output("hole_diameters", list("core.float"), "holes.diameter", "Per hole; −1 when not fitted.")
  .output("difference_regions", list("std.blob"), "golden.regions", "Differences from the reference (board frame).")
  .output("board_width", "core.float", "board_width.result", "Board width in pixels (−1: not measured).")
  .output("board_height", "core.float", "board_height.result", "Board height in pixels (−1: not measured).")
  .output("transducer_spacing", "core.float", "spacing.result", "Distance between the transducer centres in pixels (−1: not measured).")
  .output("registration_rms", "core.float", "orb_rms.result", "RMS residual of the ORB registration of the aligned board onto the aligned reference (px; −1: no registration).")
  .output("aligned", "core.image", "aligned.aligned", "The board in its own frame.")
  .output("difference", opt("core.image"), "golden.difference", "|aligned − reference|.");

w.subgraph("inspect_board", "Inspect board", "Everything that needs a localised board.", (g) => {
  g.input("color", "core.image", "").input("gray", "core.image", "").input("reference_gray", "core.image", "").input("pose", "std.transform2d", "")
    .input("golden_tolerance", "core.float", "").input("min_defect_area", "core.int", "").input("review_area", "core.float", "").input("pin_min_intensity", "core.float", "")
    .input("pin_regions", list("std.rotated_rectangle"), "").input("crystal_region", list("std.rotated_rectangle"), "").input("hole_circles", list("std.circle"), "")
    .input("transducer_left", "std.circle", "").input("transducer_right", "std.circle", "").input("board_outline", "std.rotated_rectangle", "").input("care_region", "std.region", "");
  g.column(0);
  g.node("fixture", "std.fixture.found_in", { pose: inp("pose"), image: inp("gray") });
  g.op("aligned", { call: "align_board" }, { image: inp("gray"), pose: inp("pose") });
  g.node("reference_pose", "std.transform2d.make", { from: k("board"), to: k("reference"), x: k(656.5), y: k(530), angle: k(deg(0)), scale: k(1) });
  g.op("aligned_reference", { call: "align_board" }, { image: inp("reference_gray"), pose: c("reference_pose.value") });
  g.column();
  // Golden comparison in the board frame
  g.node("care", "std.roi.mask", { image: c("aligned_reference.aligned"), roi: inp("care_region") });
  g.node("golden", "std.inspect.golden", { image: c("aligned.aligned"), reference: c("aligned_reference.aligned"), registration: k("same_frame"), care: e("$care.mask"), tolerance: inp("golden_tolerance"), polarity: k("either"), min_area: inp("min_defect_area"), brightness: k("match_mean") });
  // Feature-based registration as a second, independent check of the alignment
  g.node("orb_image", "opencv.features2d.orb", { image: c("aligned.aligned"), max_features: k(800) });
  g.node("orb_reference", "opencv.features2d.orb", { image: c("aligned_reference.aligned"), max_features: k(800) });
  g.node("matches", "std.features.match", { query: c("orb_reference.descriptors"), train: c("orb_image.descriptors"), k: k(2), ratio: k(0.8) });
  g.node("pairs", "std.features.matched_points", { matches: c("matches.matches"), query_keypoints: c("orb_reference.keypoints"), train_keypoints: c("orb_image.keypoints") });
  g.node("register", "std.features.estimate_transform", { from_points: c("pairs.query_points"), to_points: c("pairs.train_points"), model: k("similarity"), threshold: k(3), min_inliers: k(12) });
  g.node("orb_rms_px", "std.pixel_length.to_number", { value: e("$register.registration.rms_residual"), unit: k("px") });
  g.node("orb_rms", "std.value.identity", { value: e("if $register.valid then $orb_rms_px.number else -1.0") });
  g.column();
  // Assembly
  g.node("pins", "std.inspect.presence", { image: inp("gray"), regions: inp("pin_regions"), fixture: e("$fixture.fixture"), measure: k("mean_intensity"), present_min: inp("pin_min_intensity"), present_max: k(255), min_coverage: k(0.9) });
  g.node("crystal", "std.inspect.presence", { image: inp("gray"), regions: inp("crystal_region"), fixture: e("$fixture.fixture"), measure: k("mean_intensity"), present_min: k(120), present_max: k(255) });
  g.op("holes", { for_each: { body: "inspect_hole", item: "hole", max_iterations: 8, keep: "found" } }, { items: inp("hole_circles"), image: inp("gray"), fixture: c("fixture.fixture") });
  g.node("holes_found", "std.list.length", { list: c("holes.kept") });
  g.column();
  // Geometry
  g.node("board", "std.find.rectangle", { image: inp("gray"), region: inp("board_outline"), fixture: e("$fixture.fixture"), calipers: k(12), search_length: k(40), transition: k("either"), inlier_distance: k(2), min_contrast: k(15) });
  g.node("board_value", "std.optional.unwrap_or", { optional: c("board.rectangle"), fallback: k({ center: { x: 0, y: 0, frame: "image" }, width: 0, height: 0, angle: deg(0) }) });
  g.node("board_fields", "std.rotated_rectangle.fields", { value: c("board_value.value") });
  g.node("board_width", "std.value.identity", { value: e("if $board.valid then $board_fields.width else -1.0") });
  g.node("board_height", "std.value.identity", { value: e("if $board.valid then $board_fields.height else -1.0") });
  g.node("left", "std.find.circle", { image: inp("gray"), region: inp("transducer_left"), fixture: e("$fixture.fixture"), calipers: k(36), search_length: k(40), direction: k("outward"), transition: k("light_to_dark"), min_contrast: k(15), inlier_distance: k(2) });
  g.node("right", "std.find.circle", { image: inp("gray"), region: inp("transducer_right"), fixture: e("$fixture.fixture"), calipers: k(36), search_length: k(40), direction: k("outward"), transition: k("light_to_dark"), min_contrast: k(15), inlier_distance: k(2) });
  g.node("left_value", "std.optional.unwrap_or", { optional: c("left.circle"), fallback: k({ center: { x: 0, y: 0, frame: "image" }, radius: 0 }) });
  g.node("right_value", "std.optional.unwrap_or", { optional: c("right.circle"), fallback: k({ center: { x: 0, y: 0, frame: "image" }, radius: 0 }) });
  g.node("spacing_measure", "std.geometry.distance", { a: e("$left_value.value.center"), b: e("$right_value.value.center") });
  g.node("spacing", "std.value.identity", { value: e("if $left.valid and $right.valid then $spacing_measure.distance else -1.0") });
  g.column();
  g.node("golden_area", "std.value.identity", { value: e("if length($golden.regions) > 0 then $golden.regions[0].pixel_count else 0.0") });
  const LS = { type_args: { t: list("core.string") } };
  g.node("f_pins", "std.value.identity", { value: e("if $pins.absent > 0 then [\"pin missing or displaced (\" + to_string($pins.absent) + \" of 4)\"] else []") }, LS);
  g.node("f_crystal", "std.value.identity", { value: e("if $crystal.absent > 0 then [\"crystal missing\"] else []") }, LS);
  g.node("f_holes", "std.value.identity", { value: e("if $holes_found.result < 4 then [\"mounting hole not fitted (\" + to_string(4 - $holes_found.result) + \")\"] else []") }, LS);
  g.node("f_rings", "std.value.identity", { value: e("if not ($left.valid and $right.valid) then [\"transducer ring not found\"] else []") }, LS);
  g.node("f_golden", "std.value.identity", { value: e("if length($golden.regions) > 0 then [\"difference from the reference: \" + to_string(length($golden.regions)) + \" region(s), largest \" + to_string($golden_area.result) + \" px\"] else []") }, LS);
  g.node("f_1", "std.list.concat", { a: c("f_pins.result"), b: c("f_crystal.result") });
  g.node("f_2", "std.list.concat", { a: c("f_1.result"), b: c("f_holes.result") });
  g.node("f_3", "std.list.concat", { a: c("f_2.result"), b: c("f_rings.result") });
  g.node("findings", "std.list.concat", { a: c("f_3.result"), b: c("f_golden.result") });
  g.node("outcome", "std.value.identity", { value: e(
    "if $pins.absent > 0 or $crystal.absent > 0 or not ($left.valid and $right.valid) then \"bad\" " +
    "else if length($golden.regions) == 0 then \"good\" " +
    "else if $golden_area.result < @review_area then \"manual_review\" else \"bad\"") });
  inspectOutputs(g);
});
export { w };

w.subgraph("not_localized", "Board not localised", "No clear board pose: nothing can be judged. The outcome is unknown, a valid answer; measurements are −1, never plausible zeros.", (g) => {
  g.input("gray", "core.image", "");
  g.node("outcome", "std.value.identity", { value: k("unknown") });
  g.node("findings", "std.value.identity", { value: e("[\"board not localised\"]") });
  g.node("pins", "std.value.identity", { value: k(-1) });
  g.node("minus_one", "std.value.identity", { value: k(-1.0) });
  g.node("holes", "std.list.empty", {}, { type_args: { t: "core.float" } });
  g.node("regions", "std.list.empty", {}, { type_args: { t: "std.blob" } });
  g.node("none_image", "std.optional.none", {}, { type_args: { t: "core.image" } });
  g.output("outcome", "core.string", "outcome.result", "").output("findings", list("core.string"), "findings.result", "")
   .output("pins_present", "core.int", "pins.result", "").output("holes_found", "core.int", "pins.result", "")
   .output("hole_diameters", list("core.float"), "holes.list", "").output("difference_regions", list("std.blob"), "regions.list", "")
   .output("board_width", "core.float", "minus_one.result", "").output("board_height", "core.float", "minus_one.result", "")
   .output("transducer_spacing", "core.float", "minus_one.result", "").output("registration_rms", "core.float", "minus_one.result", "")
   .output("aligned", "core.image", "gray_out.result", "").output("difference", opt("core.image"), "none_image.optional", "");
  g.node("gray_out", "std.value.identity", { value: inp("gray") });
});

w.column(0);
w.node("load", "std.image.load", { path: inp("image_path") });
w.node("reference", "std.image.load", { path: inp("reference_path"), frame: k("reference") });
w.node("pattern", "std.pattern.load", { path: inp("pattern_path") });
w.column();
w.node("gray", "std.image.to_grayscale", { image: c("load.image") });
w.node("reference_gray", "std.image.to_grayscale", { image: c("reference.image") });
w.column();
w.op("locate", { call: "locate_board" }, { image: c("gray.image"), model: c("pattern.model"), min_score: inp("min_score") });
w.node("pose", "std.optional.unwrap_or", { optional: c("locate.pose"), fallback: k({ from: "board", to: "image", x: 0, y: 0, angle: deg(0), scale: 1 }) });
w.column();
w.op("inspect", { if: { then: "inspect_board", else: "not_localized" } }, {
  condition: c("locate.found"), color: c("load.image"), gray: c("gray.image"), reference_gray: c("reference_gray.image"), pose: c("pose.value"),
  golden_tolerance: inp("golden_tolerance"), min_defect_area: inp("min_defect_area"), review_area: inp("review_area"), pin_min_intensity: inp("pin_min_intensity"),
  pin_regions: v("pin_regions"), crystal_region: v("crystal_region"), hole_circles: v("hole_circles"), transducer_left: v("transducer_left"),
  transducer_right: v("transducer_right"), board_outline: v("board_outline"), care_region: v("care_region"),
});
w.column();
w.node("board_axes", "std.draw", { value: c("locate.pose"), color: k("#22d3ee"), label: k("board fixture") });
w.node("regions_drawn", "std.draw", { value: c("inspect.difference_regions"), color: k("#ef4444"), label: k("difference") });
w.output("outcome", "core.string", "inspect.outcome", "good, manual_review, bad or unknown (illustrative policy; VisA labels only normal/anomaly).")
 .output("findings", list("core.string"), "inspect.findings", "Why.")
 .output("localized", "core.bool", "locate.found", "Whether the board was localised.")
 .output("match", opt("std.pattern_match"), "locate.best", "The board match: position, angle, score.")
 .output("pins_present", "core.int", "inspect.pins_present", "Header pins found (of 4; −1 not inspected).")
 .output("holes_found", "core.int", "inspect.holes_found", "Mounting holes fitted (of 4).")
 .output("hole_diameters", list("core.float"), "inspect.hole_diameters", "px; −1 when not fitted.")
 .output("board_width", "core.float", "inspect.board_width", "px (−1: not measured).")
 .output("board_height", "core.float", "inspect.board_height", "px (−1: not measured).")
 .output("transducer_spacing", "core.float", "inspect.transducer_spacing", "Centre distance in px (−1: not measured).")
 .output("registration_rms", "core.float", "inspect.registration_rms", "ORB residual registration RMS in px (−1: none).")
 .output("difference_regions", list("std.blob"), "inspect.difference_regions", "Differences from the reference, board frame.")
 .output("aligned_board", "core.image", "inspect.aligned", "The board in its own frame.")
 .output("difference", opt("core.image"), "inspect.difference", "|aligned − reference| (board frame).")
 .output("board_axes", "std.drawing", "board_axes.drawing", "The fixture.")
 .output("difference_outlines", "std.drawing", "regions_drawn.drawing", "Difference regions.");
w.group("g_load", "Load and preprocess", ["load", "reference", "pattern", "gray", "reference_gray"], "#64748b");
w.group("g_locate", "Localisation (persistent pattern, ±180°)", ["locate", "pose"], "#0ea5e9");
w.group("g_inspect", "Detailed inspection only when localised", ["inspect"], "#22c55e");
w.note("n1", "Coordinates of pins, holes, transducers and the board are in the board frame, measured once on the reference image (training split). Ground truth is never read here.", 0, -200, 420);
w.write(join(dir, "inspect_pcb.ovflow.json"), ov, { image_path: "../cache/visa/extracted/pcb1/Data/Images/Normal/0000.JPG" });
console.log("written");
