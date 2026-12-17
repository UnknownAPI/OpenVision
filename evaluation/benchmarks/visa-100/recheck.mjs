#!/usr/bin/env node
// Judges a recorded run again after a defect of the harness's check was
// fixed. The first verdict stays in the record (`check`); the new one is
// added as `rechecks`, with the reason. The project's state is the one now.
//
//   node recheck.mjs results/<file>.json --ov-mcp PATH --reason "..."
import { readFileSync, writeFileSync } from "node:fs";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";
import { STAGES } from "./stages.mjs";

const file = process.argv[2];
const arg = (n) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : undefined; };
const reason = arg("reason");
if (!file || !reason) throw new Error("usage: node recheck.mjs <result> --ov-mcp PATH --reason TEXT");
const record = JSON.parse(readFileSync(file, "utf8"));
const root = record.workspace;
const mcp = await McpClient.start(arg("ov-mcp"), ["--root", root, "--profile", "write", "--allow-training"]);
const tools = await mcp.tools();
const check = await STAGES[record.stage].check(record.answer ?? "", { mcp, tools, root, record });
await mcp.close();
record.rechecks = [...(record.rechecks ?? []), { at: new Date().toISOString(), reason, check }];
writeFileSync(file, JSON.stringify(record, null, 2) + "\n");
const { detail, ...shown } = check;
console.log(JSON.stringify(shown));
