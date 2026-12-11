#!/usr/bin/env node
// Independent check of D2 (plots of nested nodes) and D3 (images inside
// structured values) over MCP, on the real PCB inspection, whose
// measurements run inside an `if`, a `call` and a `for_each`:
//   inspect (if) → inspect_board → holes (for_each) → inspect_hole → find
// Steps: discovery of nested plots, a distinct path per loop iteration,
// plot_output on a nested path, an image inside an optional output listed
// and previewed, malformed paths, and handles of a superseded run.
//   OV_MCP=<ov-mcp> node scripts/verify-nested-mcp.mjs --out reports/verification/<commit>/nested-mcp.json
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { showcase, repo, extracted, arg } from "./common.mjs";
import { McpClient } from "./mcp-client.mjs";

const server = process.env.OV_MCP ?? join(repo, "target", "release", process.platform === "win32" ? "ov-mcp.exe" : "ov-mcp");
const out = arg("out", join(showcase, "reports", "verification", "nested-mcp.json"));
const img = (f) => join(extracted, "pcb1", "Data", "Images", ...f.split("/"));
const report = { generated_by: "scripts/verify-nested-mcp.mjs", server, steps: [] };
const step = async (name, f) => {
  try { const value = await f(); report.steps.push({ name, ok: true, value }); console.log(`✓ ${name}: ${JSON.stringify(value).slice(0, 300)}`); return value; }
  catch (e) { const value = { code: e.content?.code ?? e.code, message: (e.content?.message ?? e.message ?? String(e)).slice(0, 300) }; report.steps.push({ name, ok: false, value }); console.log(`✗ ${name}: ${JSON.stringify(value)}`); return undefined; }
};

const mcp = await McpClient.start(server, ["--root", showcase, "--profile", "run"], {});
const doc = (await mcp.call("open_workflow", { path: "pcb-inspection/inspect_pcb.ovflow.json" })).document;
const run1 = await mcp.call("run_workflow", { document: doc, inputs: { image_path: img("Anomaly/039.JPG") }, diagnostics: "full" });
const plots = run1.spatial?.plots ?? [];
await step("plots listed (all)", () => ({ count: plots.length, plots: plots.map((p) => `${p.node}.${p.port}${p.count !== undefined ? ` ×${p.count}` : ""}`) }));
const nested = plots.filter((p) => p.node.includes("/"));
await step("nested plot paths are distinct per loop iteration", () => {
  const holes = nested.filter((p) => /holes\/\d+\//.test(p.node));
  return { nested: nested.length, hole_iterations: holes.map((p) => p.node), distinct: new Set(holes.map((p) => p.node)).size === holes.length };
});
const target = nested.find((p) => /left|right/.test(p.node)) ?? nested[0];
const plot1 = target && await step(`plot_output on ${target.node}.${target.port}`, async () => {
  const r = await mcp.call("plot_output", { document: doc, node: target.node, port: target.port, index: 0 });
  return { series: r.plot?.series?.length, markers: (r.plot?.markers ?? []).map((m) => `${m.label} [${m.state}]`), frame: r.plot?.along?.frame };
});
await step("malformed node path", () => mcp.call("plot_output", { document: doc, node: "inspect/x/left", port: "profiles", index: 0 }));
await step("node path that does not exist", () => mcp.call("plot_output", { document: doc, node: "inspect/0/nonexistent", port: "profiles", index: 0 }));

const images = run1.images ?? [];
await step("images listed, including inside structured values", () => images.map((i) => `${i.node ?? ""}.${i.port ?? i.output ?? ""}${i.path ?? ""}`));
const inner = images.find((i) => i.path);
const previewDir = dirname(out);
mkdirSync(previewDir, { recursive: true });
const firstHandle = inner?.image;
if (inner) await step(`get_image on ${inner.port}${inner.path}`, async () => {
  const r = await mcp.call("get_image", { document: doc, image: inner.image, max_dimension: 512 });
  if (mcp.lastImages[0] && !process.argv.includes("--no-preview")) writeFileSync(join(previewDir, "nested-difference.png"), Buffer.from(mcp.lastImages[0], "base64"));
  return { width: r.width, height: r.height, format: r.format, frame: r.frame, preview_saved: Boolean(mcp.lastImages[0]) };
});

// A second run on another board supersedes the first.
const run2 = await mcp.call("run_workflow", { document: doc, inputs: { image_path: img("Normal/0617.JPG") }, diagnostics: "full" });
await step("second run lists its own plots", () => ({ count: (run2.spatial?.plots ?? []).length }));
if (target) await step(`plot_output on ${target.node} after the second run (expect the second run's plot)`, async () => {
  const r = await mcp.call("plot_output", { document: doc, node: target.node, port: target.port, index: 0 });
  const markers = (r.plot?.markers ?? []).map((m) => `${m.label} [${m.state}]`);
  return { markers, differs_from_first_run: JSON.stringify(markers) !== JSON.stringify(plot1?.markers) };
});
if (firstHandle) await step("get_image with the first run's handle after the second run", async () => {
  const r = await mcp.call("get_image", { document: doc, image: firstHandle, max_dimension: 64 });
  return { width: r.width, height: r.height, note: "handle still served" };
});
await mcp.close();
writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
console.log(`-> ${out}`);
