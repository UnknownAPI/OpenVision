#!/usr/bin/env node
// Independent check of G12: MCP save_workflow into a folder that does not
// exist yet, with and without create_folders, and paths that must be
// refused. Writes only below cache/ (ignored by Git).
//   OV_MCP=<ov-mcp> node scripts/verify-save-folders.mjs --out reports/verification/<commit>/save-folders.json
import { existsSync, mkdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { showcase, repo, arg } from "./common.mjs";
import { McpClient } from "./mcp-client.mjs";

const server = process.env.OV_MCP ?? join(repo, "target", "release", process.platform === "win32" ? "ov-mcp.exe" : "ov-mcp");
const out = arg("out", join(showcase, "reports", "verification", "save-folders.json"));
const base = join(showcase, "cache", "proto", "g12");
rmSync(base, { recursive: true, force: true });
rmSync(join(showcase, "cache", "proto", "g12-escape"), { recursive: true, force: true });
mkdirSync(base, { recursive: true });
const report = { generated_by: "scripts/verify-save-folders.mjs", server, steps: [] };
const step = async (name, args, check) => {
  let value;
  try { value = { ok: true, result: await mcp.call("save_workflow", args) }; }
  catch (e) { value = { ok: false, code: e.content?.code ?? e.code, message: (e.content?.message ?? e.message).slice(0, 240) }; }
  value.check = check();
  report.steps.push({ name, args: { ...args, document: undefined }, ...value });
  console.log(`${value.ok ? "✓" : "✗"} ${name}: ${value.ok ? "saved" : `${value.code}: ${value.message}`} | ${JSON.stringify(value.check)}`);
};
const mcp = await McpClient.start(server, ["--root", showcase, "--profile", "write"], {});
const document = (await mcp.call("open_workflow", { path: "mcp-session/part_count.ovflow.json" })).document;
await step("missing folder, no option (expect not-found)", { document, path: "cache/proto/g12/new/a.ovflow.json" }, () => ({ folder_created: existsSync(join(base, "new")) }));
await step("missing nested folders with create_folders", { document, path: "cache/proto/g12/new/deeper/a.ovflow.json", create_folders: true }, () => ({ file_exists: existsSync(join(base, "new", "deeper", "a.ovflow.json")) }));
await step("`..` in the path with create_folders (expect a refusal)", { document, path: "cache/proto/g12/x/../../g12-escape/a.ovflow.json", create_folders: true }, () => ({ x_created: existsSync(join(base, "x")), escape_created: existsSync(join(showcase, "cache", "proto", "g12-escape")) }));
await step("absolute path outside the root (expect a refusal)", { document, path: join(repo, "..", "g12-outside", "a.ovflow.json").replace(/\\/g, "/"), create_folders: true }, () => ({ outside_created: existsSync(join(repo, "..", "g12-outside")) }));
await mcp.close();
mkdirSync(dirname(out), { recursive: true });
writeFileSync(out, JSON.stringify(report, null, 2) + "\n");
