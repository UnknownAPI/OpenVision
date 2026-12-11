#!/usr/bin/env node
// An agent-style engineering session over the real MCP server (ov-mcp,
// stdio): build a part-count inspection for VisA macaroni1 from an empty
// document with edit commands, make a deliberate mistake and recover from
// its structured error, run it, look at its images, benchmark it, run it
// over a dataset, save it, and open an existing showcase workflow for
// review. Every request and a summary of every response is written to
// reports/mcp-session.md (and the raw transcript to cache/).
//
//   node mcp-session.mjs
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { McpClient, McpToolError } from "./mcp-client.mjs";
import { showcase, repo, extracted } from "./common.mjs";

const exe = join(repo, "target", "release", process.platform === "win32" ? "ov-mcp.exe" : "ov-mcp");
const mcp = await McpClient.start(exe, ["--root", showcase, "--profile", "write"], {});
const log = [];
const short = (v, n = 600) => { const s = JSON.stringify(v) ?? String(v); return s.length > n ? s.slice(0, n) + " …" : s; };
async function step(title, tool, args, summarize = (r) => short(r)) {
  const started = performance.now();
  try {
    const r = await mcp.call(tool, args);
    const ms = performance.now() - started;
    log.push({ title, tool, args, ok: true, ms, summary: summarize(r) });
    console.log(`✓ ${title} (${tool}, ${ms.toFixed(0)} ms)`);
    return r;
  } catch (err) {
    const ms = performance.now() - started;
    const detail = err instanceof McpToolError ? (err.content ?? { message: err.message }) : { message: String(err) };
    log.push({ title, tool, args, ok: false, ms, summary: short(detail, 900) });
    console.log(`✗ ${title} (${tool}): ${short(detail, 200)}`);
    return { error: detail };
  }
}

const info = await step("What is this server?", "server_info", {}, (r) => short({ profile: r.profile, versions: r.versions, roots: r.roots }));
await step("Find nodes for segmentation", "search_catalog", { kind: "nodes", query: "otsu threshold", limit: 5 }, (r) => short((r.entries ?? r.items ?? []).map((x) => x.id)));
await step("Describe the blob node", "describe", { kind: "node", id: "std.segment.blobs" }, (r) => short({ inputs: r.inputs?.map((i) => i.id), outputs: r.outputs?.map((o) => o.id) }));
const created = await step("New document", "new_workflow", { name: "Macaroni part count (built over MCP)" });
const doc = created.document;

const ops = [
  { op: "set_workflow_input", id: "image_path", input: { type: "core.string", description: "A VisA macaroni1 image.", default: null } },
  { op: "set_workflow_input", id: "expected_parts", input: { type: "core.int", description: "Parts per image.", default: 4 } },
  { op: "add_node", node_type: "std.image.load", id: "load", position: null },
  { op: "set_binding", node: "load", port: "path", binding: { input: "image_path" } },
  { op: "add_node", node_type: "std.image.to_grayscale", id: "gray", position: null },
  { op: "connect", from_node: "load", from_port: "image", to_node: "gray", to_port: "image" },
  { op: "add_node", node_type: "opencv.imgproc.otsu_threshold", id: "otsu", position: null },
  { op: "connect", from_node: "gray", from_port: "image", to_node: "otsu", to_port: "image" },
  { op: "add_node", node_type: "std.segment.label", id: "labels", position: null },
  { op: "connect", from_node: "otsu", from_port: "image", to_node: "labels", to_port: "mask" },
  { op: "add_node", node_type: "std.segment.blobs", id: "parts", position: null },
  { op: "connect", from_node: "labels", from_port: "labels", to_node: "parts", to_port: "labels" },
  { op: "set_binding", node: "parts", port: "min_area", binding: { const: 8000.0 } },
  { op: "set_binding", node: "parts", port: "order", binding: { const: "area_descending" } },
  { op: "add_node", node_type: "std.value.identity", id: "outcome", position: null },
  { op: "set_binding", node: "outcome", port: "value", binding: { expression: "if $parts.count == @expected_parts then \"good\" else \"bad\"" } },
  { op: "set_workflow_output", id: "outcome", output: { type: "core.string", source: { node: "outcome", port: "result" }, description: "good when the expected number of parts is found." } },
  { op: "set_workflow_output", id: "parts", output: { type: "core.int", source: { node: "parts", port: "count" }, description: "" } },
  { op: "set_workflow_output", id: "blobs", output: { type: { type: "core.list", args: ["std.blob"] }, source: { node: "parts", port: "blobs" }, description: "" } },
];

// A deliberate mistake first: a port that does not exist.
const wrong = structuredClone(ops);
wrong[9] = { ...wrong[9], to_port: "image" };
await step("Dry run with a wrong port name (expected to be refused)", "edit_workflow", { document: doc, dry_run: true, policy: "executable", operations: wrong }, (r) => short(r, 900));
const dry = await step("Dry run of the corrected transaction", "edit_workflow", { document: doc, dry_run: true, policy: "executable", operations: ops }, (r) => short(r, 400));
await step("Apply it (first attempt forgets the revision guard)", "edit_workflow", { document: doc, policy: "executable", operations: ops });
const docs = await step("Read the document's revision", "list_documents", {});
const revision = (docs.items ?? []).find((d) => d.document === doc || d.id === doc)?.revision ?? 0;
const applied = await step("Apply it as one transaction, guarded by the revision", "edit_workflow", { document: doc, expected_revision: revision, policy: "executable", operations: ops, description: "Part count from Otsu segmentation" }, (r) => short(r, 700));
await step("Check an alternative outcome expression without changing anything", "check_expression", { document: doc, target: { kind: "input", node: "outcome", port: "value" }, text: "if $parts.count == @expected_parts then \"good\" else if $parts.count == 0 then \"unknown\" else \"bad\"" });
await step("Check a wrong expression (a typo in the node name)", "check_expression", { document: doc, target: { kind: "input", node: "outcome", port: "value" }, text: "$part.count == 4" });
await step("Compact view of what was built", "inspect_workflow", { document: doc, view: "compact" }, (r) => short(r, 1200));

const sample = (cls, n) => join(extracted, "macaroni1", "Data", "Images", cls, n);
const run1 = await step("Run on a normal image", "run_workflow", { document: doc, inputs: { image_path: sample("Normal", "0000.JPG") }, budget: { max_duration_ms: 20000 } }, (r) => short({ status: r.status, outcome: r.outputs?.outcome?.value, parts: r.outputs?.parts?.value, images: r.images?.map((i) => `${i.node}.${i.port} ${i.width}×${i.height} ${i.format}`) }));
const run1Images = mcp.lastImages;
const mask = run1.images?.find((i) => i.node === "otsu" && i.port === "image")?.image;
await step("Look at the Otsu mask", "get_image", { document: doc, image: mask, max_dimension: 512 }, (r) => short({ ...r, data: undefined }));
const previewDir = join(showcase, "reports", "media");
mkdirSync(previewDir, { recursive: true });
if (mcp.lastImages[0]) writeFileSync(join(previewDir, "mcp-session-otsu-mask.png"), Buffer.from(mcp.lastImages[0], "base64"));
const gray = run1.images?.find((i) => i.node === "gray" && i.port === "image")?.image;
await step("Histogram of the gray image (is Otsu's split plausible?)", "image_histogram", { document: doc, image: gray }, (r) => short(r, 400));
await step("Exact value of a background pixel", "sample_values", { document: doc, image: gray, x: 40, y: 40 });
await step("Exact value of a part pixel", "sample_values", { document: doc, image: gray, x: 540, y: 250 });
await step("Run on an anomalous image", "run_workflow", { document: doc, inputs: { image_path: sample("Anomaly", "000.JPG") } }, (r) => short({ status: r.status, outcome: r.outputs?.outcome?.value, parts: r.outputs?.parts?.value }));
await step("Benchmark (warm, in-process)", "benchmark_workflow", { document: doc, inputs: { image_path: sample("Normal", "0000.JPG") }, iterations: 10, warmup: 2 }, (r) => short(r, 1500));
await step("Read the quick dataset", "read_dataset", { dataset: "cache/visa/extracted/macaroni1/quick.ovdata.json", limit: 3 }, (r) => short({ name: r.name, samples: r.total ?? r.samples?.length, first: r.samples?.[0] }));
await step("Run the workflow over the quick dataset", "run_batch", { document: doc, dataset: "cache/visa/extracted/macaroni1/quick.ovdata.json", input: "image_path", outcome: "outcome" }, (r) => short({ counts: r.report?.counts, agreement: r.report?.agreement, duration_ms: r.report?.duration_ms }, 1200));
mkdirSync(join(showcase, "mcp-session"), { recursive: true });
await step("Save it", "save_workflow", { document: doc, path: "mcp-session/part_count.ovflow.json", overwrite_external_changes: true });
const hybrid = await step("Open the hybrid workflow for review", "open_workflow", { path: "hybrid-inspection/inspect_hybrid.ovflow.json" });
await step("Summary of the hybrid workflow", "inspect_workflow", { document: hybrid.document, view: "summary" }, (r) => short(r, 1500));
await step("Neighbourhood of the decision", "inspect_workflow", { document: hybrid.document, view: "neighbourhood", node: "inspect", depth: 1 }, (r) => short(r, 1200));
const pcb = await step("Open the classical PCB workflow", "open_workflow", { path: "pcb-inspection/inspect_pcb.ovflow.json" });
const pcbRun = await step("Run it on the reference board (with diagnostics)", "run_workflow", { document: pcb.document, inputs: { image_path: join(extracted, "pcb1", "Data", "Images", "Normal", "0083.JPG") }, diagnostics: "full" }, (r) => short({ status: r.status, outcome: r.outputs?.outcome?.value, plots: r.spatial?.plots }, 1200));
const plot = (pcbRun.spatial?.plots ?? [])[0];
if (plot) await step("Read a diagnostic plot (caliper / fit profile)", "plot_output", { document: pcb.document, node: plot.node, port: plot.port, index: 0 }, (r) => short(r, 1500));
else log.push({ title: "Read a diagnostic plot", tool: "plot_output", args: {}, ok: false, ms: 0, summary: "run_workflow listed no plots for this workflow" });
await mcp.close();

const md = [
  "# MCP engineering session (recorded)",
  "",
  "Generated by `scripts/mcp-session.mjs` against `ov-mcp` (stdio, profile `write`, root = this showcase). Every step below is a real tool call; summaries are truncated JSON of the structured result. Errors are shown as the server returned them.",
  "",
  `Server: ${short(info.versions ?? info, 300)}`,
  "",
  "| # | Step | Tool | Result | ms |",
  "| --- | --- | --- | --- | --- |",
  ...log.map((s, i) => `| ${i + 1} | ${s.title} | \`${s.tool}\` | ${s.ok ? "ok" : "**error**"} | ${s.ms.toFixed(0)} |`),
  "",
  ...log.flatMap((s, i) => [`## ${i + 1}. ${s.title}`, "", "```json", short({ tool: s.tool, arguments: s.args }, 2500), "```", "", s.ok ? "Result:" : "Error:", "", "```json", s.summary, "```", ""]),
];
writeFileSync(join(showcase, "reports", "mcp-session.md"), md.join("\n"));
writeFileSync(join(showcase, "cache", "mcp-session-transcript.json"), JSON.stringify(mcp.transcript ?? [], null, 1));
console.log(`${log.filter((s) => s.ok).length}/${log.length} steps ok -> reports/mcp-session.md`);
