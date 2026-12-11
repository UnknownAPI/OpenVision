#!/usr/bin/env node
// Prepares the model resources the showcase uses, in its cache. Nothing is
// downloaded here and no weights are committed: the published models come
// from the repository's pretrained-verification cache
// (node fixtures/pretrained/fetch.mjs), whose manifest records their
// sources, SHA-256 and licences.
//
//   node prepare-models.mjs [--ov path/to/ov]
//
// 1. SqueezeNet 1.0 (ONNX Model Zoo, BSD-2-Clause weights) becomes a
//    feature extractor: the graph outputs are replaced by the intermediate
//    tensors fire3/concat_1 (128 ch, stride 4) and fire5/concat_1 (256 ch,
//    stride 8), and the input's height and width become dynamic. Every
//    weight and node is kept (scripts/onnx-outputs.mjs).
// 2. `ov resource create` turns it into an OpenVision model resource with
//    its preprocessing (Caffe conventions, as verified for this model).
// 3. The verified PP-OCRv5 recogniser resource is referenced in place.
import { copyFileSync, existsSync, mkdirSync, rmSync, readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const repo = resolve(showcase, "..", "..");
const argv = process.argv.slice(2);
const ov = argv.includes("--ov") ? argv[argv.indexOf("--ov") + 1] : join(repo, "target", "release", process.platform === "win32" ? "ov.exe" : "ov");
const pretrained = resolve(process.env.OV_PRETRAINED_CACHE ?? join(repo, "fixtures", "pretrained", "cache"));
const cache = resolve(process.env.OV_SHOWCASE_CACHE ?? join(showcase, "cache"));
const models = join(cache, "models");
mkdirSync(models, { recursive: true });

function fail(m) { console.error(`prepare-models: ${m}`); process.exit(2); }
const sha256 = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");

const squeezenet = join(pretrained, "squeezenet1.0-12", "data", "squeezenet1.0-12", "squeezenet1.0-12.onnx");
if (!existsSync(squeezenet)) fail(`${squeezenet} is missing: run node fixtures/pretrained/fetch.mjs first`);
const expected = JSON.parse(readFileSync(join(repo, "fixtures", "pretrained", "manifest.json"), "utf8"));
const entry = JSON.stringify(expected).includes(sha256(squeezenet));
if (!entry) fail(`${squeezenet}: its SHA-256 is not the one fixtures/pretrained/manifest.json records`);

const extractor = join(models, "squeezenet_features.onnx");
if (!existsSync(extractor)) {
  execFileSync(process.execPath, [join(here, "onnx-outputs.mjs"), "write", squeezenet, extractor, "fire3/concat_1,fire5/concat_1", "--dynamic"], { stdio: "inherit" });
}

const resourceDir = join(models, "squeezenet_features", "1.0.0");
const resource = join(resourceDir, "squeezenet_features.ovmodel.json");
if (!existsSync(resource)) {
  mkdirSync(resourceDir, { recursive: true });
  const options = {
    id: "showcase.squeezenet_features",
    version: "1.0.0",
    name: "SqueezeNet 1.0 features (fire3, fire5)",
    description: "ImageNet-pretrained SqueezeNet 1.0 of the ONNX Model Zoo with its graph outputs replaced by two intermediate feature maps: fire3/concat_1 (128 channels, 1/4 of the input) and fire5/concat_1 (256 channels, 1/8). Height and width of the input are dynamic. Used as a frozen feature extractor for a PaDiM-style anomaly model whose statistics are computed by an OpenVision workflow from normal images.",
    task: "embedding",
    licence: "BSD-2-Clause",
    source: "https://github.com/onnx/models (validated/vision/classification/squeezenet/model/squeezenet1.0-12.onnx), outputs rewritten by examples/real-world-showcase/scripts/onnx-outputs.mjs",
    author: "DeepScale (Iandola et al.), converted by the ONNX Model Zoo",
    training_data: "ImageNet (ILSVRC 2012); ImageNet's own terms apply to the training data",
    notes: "Not trained on any industrial data. Weights are not redistributed by OpenVision; see fixtures/pretrained/manifest.json for the original's licence notes.",
    preprocessing: {
      input: "data_0", channels: "bgr", layout: "nchw", element: "f32", crop: "none",
      resize: { mode: "stretch", width: 448, height: 448, interpolation: "area" },
      scale: 1, mean: [104, 117, 123],
    },
  };
  const out = execFileSync(ov, ["resource", "create", extractor, "--to", resource, "--options", JSON.stringify(options), "--json"]).toString();
  console.log(JSON.parse(out).schema, "->", resource);
}
// Remove the intermediate copy: the resource holds its own verified file.
rmSync(extractor, { force: true });

// PP-OCRv5 English recogniser (optional: Demonstration J).
const ocrSource = join(pretrained, "en_PP-OCRv5_mobile_rec");
const ocrDir = join(models, "ppocr_rec", "5.0.0");
const ocrResource = join(ocrDir, "ppocr_rec.ovmodel.json");
if (!existsSync(join(ocrSource, "inference.onnx"))) {
  console.log("PP-OCRv5 recogniser not in the pretrained cache (optional; node fixtures/pretrained/fetch.mjs fetches it)");
} else if (!existsSync(ocrResource)) {
  const onnx = join(ocrSource, "inference.onnx");
  if (!JSON.stringify(expected).includes(sha256(onnx))) fail(`${onnx}: its SHA-256 is not the one fixtures/pretrained/manifest.json records`);
  mkdirSync(ocrDir, { recursive: true });
  copyFileSync(join(ocrSource, "dict.txt"), join(ocrDir, "dict.txt"));
  const options = {
    id: "showcase.ppocr_rec", version: "5.0.0", name: "PP-OCRv5 English mobile text-line recogniser",
    description: "PaddleOCR PP-OCRv5 mobile English recogniser (ONNX, as pinned in fixtures/pretrained/manifest.json). One text line in, per-step class scores out: blank, 436 dictionary characters, space. The showcase resizes its crops to 320 × 48 (the crop's own aspect ratio is chosen near 320:48).",
    task: "ocr", licence: "Apache-2.0",
    source: "https://huggingface.co/PaddlePaddle/en_PP-OCRv5_mobile_rec_onnx (revision 3fafbc3b5dcf93dd72add9f48368be8a3a2cd33b)",
    author: "PaddlePaddle (PaddleOCR)", training_data: "not stated by the repository",
    notes: "Weights are not redistributed by OpenVision.",
    preprocessing: { input: "x", channels: "bgr", layout: "nchw", element: "f32", crop: "none",
      resize: { mode: "stretch", width: 320, height: 48, interpolation: "bilinear" }, scale: 1 / 255, mean: [0.5, 0.5, 0.5], std: [0.5, 0.5, 0.5] },
  };
  const out = execFileSync(ov, ["resource", "create", onnx, "--to", ocrResource, "--options", JSON.stringify(options), "--json"]).toString();
  console.log(JSON.parse(out).schema, "->", ocrResource);
}
console.log(`feature extractor resource: ${resource}`);
