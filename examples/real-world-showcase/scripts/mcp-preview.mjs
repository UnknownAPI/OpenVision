#!/usr/bin/env node
// Runs a workflow through the MCP server and saves PNG previews of chosen
// image outputs (`get_image`), the way an agent looks at results.
//
//   node mcp-preview.mjs <workflow> <out-dir> output[,output] [input=value ...]
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { McpClient } from "./mcp-client.mjs";
import { showcase, repo } from "./common.mjs";

const [workflow, outDir, outputs, ...rest] = process.argv.slice(2);
const inputs = Object.fromEntries(rest.map((kv) => { const i = kv.indexOf("="); const v = kv.slice(i + 1); let p; try { p = JSON.parse(v); } catch { p = v; } return [kv.slice(0, i), p]; }));
const exe = join(repo, "target", "release", process.platform === "win32" ? "ov-mcp.exe" : "ov-mcp");
const mcp = await McpClient.start(exe, ["--root", showcase, "--profile", "run"], { log: (m) => console.error(m) });
const doc = (await mcp.call("open_workflow", { path: resolve(workflow) })).document;
const run = await mcp.call("run_workflow", { document: doc, inputs });
mkdirSync(outDir, { recursive: true });
const images = run.images ?? [];
for (const name of outputs.split(",")) {
  const [nodeId, port] = name.split("."); const handle = images.find((i) => i.node === nodeId && i.port === port)?.image;
  if (handle === undefined) { console.error(`no image handle for ${name}; images: ${JSON.stringify(images).slice(0, 600)}`); continue; }
  await mcp.call("get_image", { document: doc, image: handle, max_dimension: 1024 });
  const file = join(outDir, `${name}.png`);
  writeFileSync(file, Buffer.from(mcp.lastImages[0], "base64"));
  console.log(file);
}
await mcp.close();
