#!/usr/bin/env node
// Demonstration J, identification on VisA PCB1: the board's printed type
// marking ("HC-SR04") is read by a pretrained text recogniser after
// classical alignment:
//   identification/read_board_marking.ovflow.json
// The board is localised and aligned (the same functions as the hybrid
// workflow), the marking is cropped through a fixture-relative region of
// the board frame, turned upright, and read by PP-OCRv5 (greedy CTC). The
// recognised text is untrusted data: it is only compared with the expected
// marking, never used as a path, command or expression.
import { join, resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { mkdirSync, readFileSync, existsSync } from "node:fs";
import { Workflow, c, inp, k, e } from "./wf.mjs";
import { locateBoard, alignBoard } from "./library.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const ov = join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const dir = join(showcase, "identification");
mkdirSync(dir, { recursive: true });
const dictPath = join(showcase, "cache", "models", "ppocr_rec", "5.0.0", "dict.txt");
if (!existsSync(dictPath)) { console.error(`${dictPath} is missing: run scripts/prepare-models.mjs`); process.exit(2); }
// The recogniser's classes: blank, the dictionary in order, then a space (the trailing class).
const characters = readFileSync(dictPath, "utf8").replace(/\r/g, "").split("\n").filter((l, i, a) => !(i === a.length - 1 && l === ""));

const w = new Workflow("Board identification — read the printed type marking",
  "VisA PCB1: the board is localised by its shape pattern (±180°) and aligned into its own frame; the printed marking is cropped through a region fixed in that frame, turned upright, and read by the PP-OCRv5 English recogniser (Apache-2.0) with greedy CTC decoding. The image is good when the text equals the expected marking, manual_review when it differs or the reading is weak, unknown when the board is not found. Recognised text is untrusted data.");
locateBoard(w); alignBoard(w);
w.subgraph("read_marking", "Read marking", "Crop the marking region of the aligned board, turn it upright, recognise.", (g) => {
  g.input("color", "core.image", "").input("pose", "std.transform2d", "").input("model", "ai.model", "").input("marking_region", "std.rectangle", "In the board frame.");
  g.op("aligned", { call: "align_board" }, { image: inp("color"), pose: inp("pose") });
  g.node("crop", "std.image.crop", { image: c("aligned.aligned"), rectangle: inp("marking_region") });
  g.node("upright", "std.image.rotate", { image: c("crop.image"), angle: k({ unit: "deg", value: 180 }) });
  g.node("prepare", "ai.preprocess", { model: inp("model"), image: c("upright.image") });
  g.node("infer", "ai.infer", { model: inp("model"), inputs: c("prepare.inputs"), backend: k("openvision.onnx") });
  g.node("scores", "ai.tensor_map.get", { map: c("infer.outputs"), name: k("fetch_name_0") });
  g.node("decode", "ai.ocr.ctc_decode", { scores: c("scores.tensor"), characters: k(characters), trailing: k(" "), blank: k(0), softmax: k(false) });
  g.output("text", "core.string", "decode.text", "Untrusted.").output("score", "core.float", "decode.score", "Mean of the chosen classes' softmax values.")
    .output("crop", "core.image", "upright.image", "What the recogniser sees (before its resize).");
});
w.subgraph("no_board", "No board", "Nothing to read.", (g) => {
  g.input("color", "core.image", "").input("pose", "std.transform2d", "").input("model", "ai.model", "").input("marking_region", "std.rectangle", "");
  g.node("text", "std.value.identity", { value: k("") });
  g.node("score", "std.value.identity", { value: k(0.0) });
  g.node("crop", "std.value.identity", { value: inp("color") });
  g.output("text", "core.string", "text.result", "").output("score", "core.float", "score.result", "").output("crop", "core.image", "crop.result", "");
});
w.input("image_path", "core.string", "", "../cache/visa/extracted/pcb1/Data/Images/Anomaly/039.JPG")
  .input("pattern_path", "core.string", "", "../cache/patterns/pcb1_board.ovpattern.json")
  .input("model_path", "core.string", "", "../cache/models/ppocr_rec/5.0.0/ppocr_rec.ovmodel.json")
  .input("model_sha256", "core.string", "", "")
  .input("expected_marking", "core.string", "", "HC-SR04")
  .input("min_score", "core.float", "Pattern score for a localisation.", 0.3)
  .input("min_text_score", "core.float", "Below: manual_review even when the text matches.", 0.8)
  .input("marking_region", "std.rectangle", "Where the marking is, in the board frame (px of the aligned board).", { center: { x: -5, y: 70, frame: "board" }, width: 236, height: 56 });
w.column(0);
w.node("load", "std.image.load", { path: inp("image_path") });
w.node("gray", "std.image.to_grayscale", { image: c("load.image") });
w.node("pattern", "std.pattern.load", { path: inp("pattern_path") });
w.node("model", "ai.model.open", { path: inp("model_path"), version: k("5.0.0"), sha256: inp("model_sha256") });
w.column();
w.op("locate", { call: "locate_board" }, { image: c("gray.image"), model: c("pattern.model"), min_score: inp("min_score") });
w.node("pose", "std.optional.unwrap_or", { optional: c("locate.pose"), fallback: k({ from: "board", to: "image", x: 0, y: 0, angle: { unit: "deg", value: 0 }, scale: 1 }) });
w.column();
w.op("read", { if: { then: "read_marking", else: "no_board" } }, { condition: c("locate.found"), color: c("load.image"), pose: c("pose.value"), model: c("model.model"), marking_region: inp("marking_region") });
w.column();
w.node("matches", "std.value.identity", { value: e("$read.text == @expected_marking") });
w.node("outcome", "std.value.identity", { value: e(
  "if not $locate.found then \"unknown\" else if $matches.result and $read.score >= @min_text_score then \"good\" else \"manual_review\"") });
w.output("outcome", "core.string", "outcome.result", "good (expected marking read), manual_review (different or weak reading), unknown (no board).")
  .output("text", "core.string", "read.text", "Recognised text (untrusted).")
  .output("score", "core.float", "read.score", "")
  .output("matches", "core.bool", "matches.result", "")
  .output("localized", "core.bool", "locate.found", "")
  .output("marking", "core.image", "read.crop", "The upright crop.");
w.group("g_align", "Classical localisation", ["gray", "pattern", "locate", "pose"], "#0ea5e9");
w.group("g_read", "Fixture-relative crop + OCR", ["model", "read"], "#a855f7");
w.write(join(dir, "read_board_marking.ovflow.json"), ov);
console.log(`identification workflow written (${characters.length} dictionary classes)`);
