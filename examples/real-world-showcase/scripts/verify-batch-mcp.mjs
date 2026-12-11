#!/usr/bin/env node
// Independent check of D6 (outcome agreement) and G8 (batch overrides) over
// MCP run_batch: the surface inspection on the macaroni1 quick profile with
// the tuned settings as `inputs`, an attempt to override the sample input,
// and the hybrid's agreement on the pcb1 quick profile.
//   OV_MCP=<ov-mcp> node scripts/verify-batch-mcp.mjs --out reports/verification/<commit>/batch-mcp.json
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { showcase, repo, arg } from "./common.mjs";
import { McpClient } from "./mcp-client.mjs";

const server = process.env.OV_MCP ?? join(repo, "target", "release", process.platform === "win32" ? "ov-mcp.exe" : "ov-mcp");
const out = arg("out", join(showcase, "reports", "verification", "batch-mcp.json"));
const report = { generated_by: "scripts/verify-batch-mcp.mjs", server, steps: [] };
const step = async (name, f) => {
  try { const value = await f(); report.steps.push({ name, ok: true, value }); console.log(`✓ ${name}: ${JSON.stringify(value).slice(0, 400)}`); }
  catch (e) { const value = { code: e.content?.code ?? e.code, message: (e.content?.message ?? e.message).slice(0, 300) }; report.steps.push({ name, ok: false, value }); console.log(`✗ ${name}: ${JSON.stringify(value)}`); }
};
const mcp = await McpClient.start(server, ["--root", showcase, "--profile", "run"], {});
const surface = (await mcp.call("open_workflow", { path: "surface-inspection/inspect_surface.ovflow.json" })).document;
const pick = ({ report: r }) => ({ inputs: r.inputs, counts: r.counts, by_expected: r.by_expected, agreement: r.agreement });
await step("run_batch with tuned inputs (macaroni1 quick)", async () => pick(await mcp.call("run_batch", { document: surface, dataset: "cache/visa/extracted/macaroni1/quick.ovdata.json", input: "image_path", outcome: "outcome", inputs: { tolerance: 20, edge_margin: 12, reject_area: 100, review_area: 60 } })));
await step("run_batch with the defaults (same profile, for contrast)", async () => pick(await mcp.call("run_batch", { document: surface, dataset: "cache/visa/extracted/macaroni1/quick.ovdata.json", input: "image_path", outcome: "outcome" })));
await step("run_batch overriding the sample input (expect a refusal)", async () => pick(await mcp.call("run_batch", { document: surface, dataset: "cache/visa/extracted/macaroni1/quick.ovdata.json", input: "image_path", outcome: "outcome", inputs: { image_path: "x.jpg" } })));
const hybrid = (await mcp.call("open_workflow", { path: "hybrid-inspection/inspect_hybrid.ovflow.json" })).document;
await step("run_batch hybrid agreement (pcb1 quick)", async () => pick(await mcp.call("run_batch", { document: hybrid, dataset: "cache/visa/extracted/pcb1/quick.ovdata.json", input: "image_path", outcome: "outcome" })));
await mcp.close();
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
