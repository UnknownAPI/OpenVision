#!/usr/bin/env node
// The harness's reference completion of a stage the agent did not finish,
// so that later stages can start (README: "a later stage may start from the
// reference result of the stage before; the report says when it did"). It
// uses the agent's own MCP server and tools, as an agent, and is recorded in
// results/ as the harness's work, never as the agent's.
//
//   node reference.mjs --stage 2 --workspace DIR --ov-mcp PATH
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const arg = (n) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : undefined; };
const stage = Number(arg("stage"));
const root = arg("workspace");
const mcp = await McpClient.start(arg("ov-mcp"), ["--root", root, "--profile", "write"]);
const steps = [];
const step = async (what, tool, args) => {
  const r = await mcp.request("tools/call", { name: tool, arguments: args });
  const v = r.structuredContent;
  steps.push({ what, tool, arguments: args, ok: !r.isError, code: r.isError ? v?.code : null,
    message: r.isError ? v?.message : null, summary: JSON.stringify(v?.answer ?? v).slice(0, 400) });
  return v?.answer ?? v;
};

if (stage === 2) {
  const D = "dataset";
  await step("merge the anomaly masks into the samples that are there", "data_change",
    { dataset: D, request: { op: "import", source: "pcb", format: "openvision.format.masks",
      parameters: { mode: "binary" }, classes: { "": "anomaly" }, duplicates: "merge" } });
  const o = await step("read the revision", "data_ask", { dataset: D, request: { op: "overview" } });
  await step("lock the test partition", "data_change", { dataset: D, request: { op: "edit", expected_revision: o.revision,
    edit: { edit: "lock_partition", partition: "test", locked: true, reason: "final evaluation only" } } });
  await step("freeze the first version", "data_change", { dataset: D, request: { op: "freeze", message: "VisA-100: images, labels, masks, partitions" } });
} else {
  throw new Error(`no reference for stage ${stage}`);
}
await mcp.close();
const record = { benchmark: "visa-100", stage, kind: "harness reference completion", workspace: root,
  at: new Date().toISOString(), steps, usage: { cost: 0 } };
mkdirSync(join(here, "results"), { recursive: true });
writeFileSync(join(here, "results", `${record.at.slice(0, 19).replaceAll(":", "")}-stage${stage}-reference.json`), JSON.stringify(record, null, 2) + "\n");
for (const s of steps) console.log(s.ok ? "ok " : "ERR", s.what, s.code ?? "", (s.message ?? s.summary).slice(0, 300));
