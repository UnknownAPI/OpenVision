#!/usr/bin/env node
// A scripted proof of the M9.5 phase 1b operations on the benchmark's data,
// through the MCP server as an agent would use it, with no language model:
// every step is fixed here, so its numbers say that the operations work on
// real data, not how well an agent uses them. Recorded in results/ as the
// harness's, with cost 0.
//
//   node proof.mjs --workspace DIR --ov-mcp PATH [--model-from DIR]
//
// DIR is a fresh workspace of workspace.mjs. --model-from names a folder
// holding a trained model resource (`*.ovmodel.json` and its file) to copy
// into the workspace for the model-to-inspection steps; they need a server
// built with ONNX Runtime.
import { cpSync, mkdirSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const arg = (n) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : undefined; };
const root = arg("workspace");
const modelFrom = arg("model-from");
if (!root || !arg("ov-mcp")) throw new Error("usage: node proof.mjs --workspace DIR --ov-mcp PATH [--model-from DIR]");
const mcp = await McpClient.start(arg("ov-mcp"), ["--root", root, "--profile", "write", "--allow-training"]);
const steps = [];
const checks = [];
const check = (what, ok, detail) => { checks.push({ what, ok: Boolean(ok), detail }); };
const step = async (what, tool, args) => {
  const started = Date.now();
  const r = await mcp.request("tools/call", { name: tool, arguments: args });
  const v = r.structuredContent;
  const images = (r.content ?? []).filter((c) => c.type === "image").length;
  steps.push({ what, tool, arguments: args, ok: !r.isError, code: r.isError ? v?.code : null,
    message: r.isError ? v?.message : null, images, ms: Date.now() - started,
    bytes: JSON.stringify(v ?? null).length, summary: JSON.stringify(v?.answer ?? v).slice(0, 300) });
  if (r.isError) console.log("ERR", what, v?.code, v?.message?.slice(0, 300));
  return r.isError ? { error: v } : v;
};
const D = "dataset";
const ask = (what, tool, request, extra = {}) => step(what, tool, { dataset: D, request, ...extra });

// 1. What exists, how to go about it, what the project says.
const caps = await step("what this server can do", "capabilities", {});
check("capabilities lists groups, components and backends", caps.groups?.length >= 8 && caps.optional_components && caps.inference_backends, null);
const topics = await step("the guidance's topics", "guidance", {});
await step("how to choose a method", "guidance", { topic: "methods" });
check("guidance is reachable", topics.topics?.some((t) => t.topic === "methods"), null);
const readme = await step("the project's README", "read_text", { path: "pcb/README.txt" });
const labels = await step("the label table", "read_text", { path: "pcb/labels.csv", lines: 5 });
check("text files are read as data", readme.untrusted && labels.total_lines === 101, labels.total_lines);

// 2. The dataset: images with labels and partitions, masks merged, test locked, frozen.
await ask("make the dataset", "data_change", { op: "create", name: "PCB" });
await ask("images, labels and partitions from the table", "data_change", { op: "import", source: "pcb/labels.csv", format: "openvision.format.table" });
const preview = await ask("what the masks would bring", "data_ask", { op: "preview_import", source: "pcb", format: "openvision.format.masks",
  parameters: { mode: "binary" }, classes: { "": "anomaly" }, duplicates: "merge" });
await ask("the masks onto the samples that are there", "data_change", { op: "import", source: "pcb", format: "openvision.format.masks",
  parameters: { mode: "binary" }, classes: { "": "anomaly" }, duplicates: "merge" });
let overview = await ask("the state of the draft", "data_ask", { op: "overview" });
await ask("lock the test partition", "data_change", { op: "edit", expected_revision: overview.answer?.revision,
  edit: { edit: "lock_partition", partition: "test", locked: true, reason: "final evaluation only" } });
await ask("freeze the first version", "data_change", { op: "freeze", message: "images, labels, masks, partitions" });
overview = await ask("the version", "data_ask", { op: "overview" });
check("100 samples in a frozen version with test locked", overview.answer?.samples === 100
  && JSON.stringify(overview.answer).includes("\"locked\":true"), JSON.stringify(preview.answer ?? preview).slice(0, 200));

// 3. A classical measurement built in one transaction, saved, run over the validation samples.
const made = await step("a new workflow", "new_workflow", { name: "Bright pixels" });
const doc = made.document;
const ops = [
  { op: "set_workflow_input", id: "image", input: { type: "core.image", description: "The board." } },
  { op: "add_node", ref: "gray", node_type: "std.image.to_grayscale" },
  { op: "set_binding", node: { $ref: "gray" }, port: "image", binding: { input: "image" } },
  { op: "add_node", ref: "bright", node_type: "std.image.threshold" },
  { op: "connect", from_node: { $ref: "gray" }, from_port: "image", to_node: { $ref: "bright" }, to_port: "image" },
  { op: "set_binding", node: { $ref: "bright" }, port: "threshold", binding: { const: 200 } },
  { op: "add_node", ref: "count", node_type: "std.image.count_nonzero" },
  { op: "connect", from_node: { $ref: "bright" }, from_port: "image", to_node: { $ref: "count" }, to_port: "image" },
  { op: "set_workflow_output", id: "bright_pixels", output: { type: "core.int", description: "Pixels above 200.", source: { node: { $ref: "count" }, port: "count" } } },
];
const edited = await step("build it in one transaction", "edit_workflow", { document: doc, expected_revision: made.revision ?? 0, operations: ops, policy: "executable" });
check("one transaction built an executable workflow", !edited.error, edited.error?.message);
const wrong = await step("a command without its op is explained", "edit_workflow", { document: doc, dry_run: true, operations: [{ node_type: "std.image.load" }] });
check("a wrong command is refused where it is wrong", wrong.error?.details?.problems?.[0]?.path === "/operations/0/op", wrong.error?.message);
await step("save it", "save_workflow", { document: doc, path: "bright.ovflow.json" });
const validation = { condition: { is: "partition", partition: "validation" } };
const ran = await ask("run it on the validation samples", "data_run", { op: "run_samples", workflow: { path: "bright.ovflow.json" },
  request: { query: validation, limit: 20, outputs: ["bright_pixels"] } });
check("a workflow ran over 20 validation samples of the versioned dataset", ran.answer?.completed === 20, JSON.stringify(ran.answer?.outputs ?? ran.error));
const locked = await ask("the locked test partition is not run", "data_run", { op: "run_samples", workflow: { path: "bright.ovflow.json" },
  request: { query: { condition: { is: "partition", partition: "test" } } } });
check("no test sample ran", locked.answer?.samples === 0 && locked.answer?.locked === 20, JSON.stringify(locked.answer ?? locked.error).slice(0, 200));

// 4. Looking at images: thumbnails of several, then a detail at full resolution.
const page = await ask("two anomalous validation samples", "data_ask", { op: "page", limit: 2,
  query: { condition: { is: "all", of: [{ is: "partition", partition: "validation" }, { is: "annotations", filter: { class: "anomaly" } }] } } });
const ids = (page.answer?.rows ?? []).map((r) => r.id);
const sheet = await step("their thumbnails", "data_image", { dataset: D, samples: ids });
const detail = await step("a detail at full resolution", "data_image", { dataset: D, sample: ids[0], region: { x: 600, y: 400, width: 256, height: 256 } });
check("thumbnails and a full-resolution crop", sheet.images?.length === ids.length && detail.full_resolution === true, ids);

// 5. From a trained model to an inspection, when one is given.
if (modelFrom) {
  mkdirSync(join(root, "models"), { recursive: true });
  cpSync(modelFrom, join(root, "models/segmenter"), { recursive: true });
  const resource = "models/segmenter/" + readdirSync(join(root, "models/segmenter")).find((f) => f.endsWith(".ovmodel.json"));
  const open = await step("an inspection from the model, without a threshold", "create_starter_workflow",
    { resource, path: "inspect_model.ovflow.json", decision: {} });
  check("the decision stays open without a threshold", open.decision?.state === "open" && open.measure === "defect_area", open.decision ?? open.error);
  const measured = await ask("the defect area on validation", "data_run", { op: "run_samples", workflow: { path: "inspect_model.ovflow.json" },
    request: { query: validation, limit: 20, outputs: ["defect_area"] } });
  check("the model's measure ran on validation", measured.answer?.completed === 20, JSON.stringify(measured.answer?.outputs ?? measured.error).slice(0, 300));
  const unsourced = await step("a threshold without its source is refused", "create_starter_workflow",
    { resource, path: "inspect_model.ovflow.json", overwrite: true, decision: { threshold: 500 } });
  check("no threshold without a source", unsourced.error?.code === "no-decision", unsourced.error?.message);
  const sourced = await step("with a threshold and its source", "create_starter_workflow",
    { resource, path: "inspect_model.ovflow.json", overwrite: true, decision: { threshold: 500, threshold_source: "a demonstration value of this proof, not a tolerance", review_margin: 200 } });
  const decided = await ask("pass or fail on validation", "data_run", { op: "run_samples", workflow: { path: "inspect_model.ovflow.json" },
    request: { query: validation, limit: 20, outputs: ["defect_area", "pass", "review_required"] } });
  check("a proposed decision runs", sourced.decision?.approved === false && decided.answer?.outputs?.pass?.valid === 20, JSON.stringify(decided.answer?.outputs ?? decided.error).slice(0, 300));
  check("parts near the threshold are sent for review", sourced.decision?.review?.approved === false && decided.answer?.outputs?.review_required?.valid === 20,
    JSON.stringify(decided.answer?.outputs?.review_required ?? decided.error).slice(0, 300));
}

await mcp.close();
const record = { benchmark: "visa-100", kind: "scripted proof of phase 1b (no language model)", workspace: root,
  at: new Date().toISOString(), steps, checks, usage: { cost: 0 } };
mkdirSync(join(here, "results"), { recursive: true });
writeFileSync(join(here, "results", `${record.at.slice(0, 19).replaceAll(":", "")}-phase1b-proof.json`), JSON.stringify(record, null, 2) + "\n");
for (const c of checks) console.log(c.ok ? "PASS" : "FAIL", c.what, c.ok ? "" : JSON.stringify(c.detail ?? "").slice(0, 300));
console.log(`${checks.filter((c) => c.ok).length}/${checks.length} checks, ${steps.length} calls, ${steps.filter((s) => !s.ok).length} refused`);
