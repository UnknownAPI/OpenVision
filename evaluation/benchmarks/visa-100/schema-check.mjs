#!/usr/bin/env node
// Do the derived request schemas work with a real provider? For a few
// operations with nested requests, the model gets one function whose
// parameters are the operation's schema (as derived, and in the portable
// form), is asked in words for a request, and the server then judges what
// it wrote. Small and bounded: two requests per case, a cost ceiling, every
// request and its cost recorded in results/.
//
//   node schema-check.mjs --model <id> --workspace DIR --ov-mcp PATH [--max-cost USD]
//                         [--cases query,import,...] [--forms full,portable]
//
// DIR is a workspace the proof (proof.mjs) has prepared: a frozen dataset
// and the workflow bright.ovflow.json.
import { execFileSync } from "node:child_process";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const results = join(here, "results");
const arg = (n, d) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : d; };
const model = arg("model");
const root = arg("workspace");
const endpoint = arg("endpoint", "https://openrouter.ai/api/v1");
const ceiling = Number(arg("max-cost", "0.5"));
if (!model || !root || !arg("ov-mcp")) throw new Error("usage: node schema-check.mjs --model <id> --workspace DIR --ov-mcp PATH");
const AUTHORIZED = 20;
const spent = () => readdirSync(results).filter((f) => f.endsWith(".json"))
  .reduce((s, f) => s + (JSON.parse(readFileSync(join(results, f), "utf8")).usage?.cost ?? 0), 0);
if (spent() + ceiling > AUTHORIZED) throw new Error(`USD ${spent().toFixed(2)} spent: over the USD ${AUTHORIZED} authorized`);
const secret = process.env.OPENROUTER_API_KEY || (process.platform === "win32"
  ? execFileSync("powershell", ["-NoProfile", "-Command", "[Environment]::GetEnvironmentVariable('OPENROUTER_API_KEY','User')"]).toString().trim() : "");
if (!secret) throw new Error("no OPENROUTER_API_KEY");

const mcp = await McpClient.start(arg("ov-mcp"), ["--root", root, "--profile", "write"]);
const tool = async (name, args) => {
  const r = await mcp.request("tools/call", { name, arguments: args });
  return { ok: !r.isError, value: r.structuredContent };
};
const opened = await tool("open_workflow", { path: "bright.ovflow.json" });
const doc = opened.value.document;
const revision = opened.value.revision ?? 0;

// Each case: where its schema comes from, what is asked in words, how the
// server judges the request written.
const cases = [
  { name: "query", from: ["data_operations", { op: "page" }],
    ask: "List the samples of the validation partition that have an annotation of class `anomaly`, 10 per page.",
    judge: (req) => tool("data_ask", { dataset: "dataset", request: { ...req, op: "page" } }) },
  { name: "import", from: ["data_operations", { op: "preview_import" }],
    ask: "Preview attaching the binary mask images found in the folder `pcb` (format `openvision.format.masks`) to the samples the dataset already has, as annotations of class `anomaly`. The images are in the dataset already.",
    judge: (req) => tool("data_ask", { dataset: "dataset", request: { ...req, op: "preview_import" } }) },
  { name: "edit command", from: ["describe", { kind: "edit_command", id: "set_binding" }],
    ask: "Bind the input port `threshold` of the node `threshold` to the constant 128.",
    judge: (req) => tool("edit_workflow", { document: doc, dry_run: true, expected_revision: revision, operations: [{ ...req, op: "set_binding" }] }) },
  { name: "study", from: ["data_operations", { op: "create_study" }],
    ask: "Write down (do not run) a study named `Bright pixels on validation` of version `v0001`, restricted to the validation partition, whose predictions come from the workflow `bright.ovflow.json`: its output `bright_pixels` becomes a score.",
    judge: (req) => tool("data_change", { dataset: "dataset", request: { ...req, op: "create_study", run: false } }) },
];

const record = { benchmark: "visa-100", kind: "schema check with a real provider", model, provider: endpoint,
  at: new Date().toISOString(), workspace: root, requests: [], usage: { prompt_tokens: 0, completion_tokens: 0, cost: 0 } };
const only = arg("cases")?.split(",");
const forms = arg("forms", "full,portable").split(",");
for (const c of cases.filter((c) => !only || only.includes(c.name))) {
  for (const form of forms) {
    if (record.usage.cost >= ceiling) break;
    const [t, args] = c.from;
    const got = await tool(t, { ...args, form });
    const schema = structuredClone(t === "describe" ? got.value.item.schema : got.value.operations[0].schema);
    // The op is fixed by the case; the model writes the rest.
    delete schema.properties?.op;
    schema.required = (schema.required ?? []).filter((r) => r !== "op");
    const parameters = schema;
    const body = { model, usage: { include: true },
      messages: [{ role: "system", content: "Call the function `submit` once, with the request that does what is asked. Use only what its schema allows." },
        { role: "user", content: c.ask }],
      tools: [{ type: "function", function: { name: "submit", description: `The request (${c.name}).`, parameters } }],
      tool_choice: { type: "function", function: { name: "submit" } } };
    const started = Date.now();
    const response = await fetch(`${endpoint}/chat/completions`, { method: "POST",
      headers: { Authorization: `Bearer ${secret}`, "Content-Type": "application/json", "X-Title": "OpenVision schema check" },
      body: JSON.stringify(body) });
    const answer = await response.json().catch(() => ({ error: { message: `HTTP ${response.status}` } }));
    const usage = answer.usage ?? {};
    record.usage.prompt_tokens += usage.prompt_tokens ?? 0;
    record.usage.completion_tokens += usage.completion_tokens ?? 0;
    record.usage.cost += usage.cost ?? 0;
    const entry = { case: c.name, form, schema_bytes: JSON.stringify(parameters).length, http: response.status,
      provider_error: answer.error ? JSON.stringify(answer.error).slice(0, 500) : null, ms: Date.now() - started, usage };
    const call = answer.choices?.[0]?.message?.tool_calls?.[0];
    if (call) {
      let req = null;
      try { req = JSON.parse(call.function.arguments); } catch { entry.unparsable = call.function.arguments.slice(0, 500); }
      if (req) {
        entry.request = req;
        const judged = await c.judge(req);
        entry.accepted = judged.ok;
        entry.server = judged.ok ? "accepted" : `${judged.value?.code}: ${judged.value?.message}`.slice(0, 500);
      }
    } else if (!entry.provider_error) {
      entry.no_call = (answer.choices?.[0]?.message?.content ?? "").slice(0, 300);
    }
    record.requests.push(entry);
    console.log(c.name.padEnd(13), form.padEnd(9), String(entry.schema_bytes).padStart(6) + "B", entry.provider_error ? "PROVIDER " + entry.provider_error.slice(0, 160)
      : entry.accepted ? "accepted" : `refused ${entry.server ?? entry.no_call ?? entry.unparsable ?? ""}`.slice(0, 220));
  }
}
await mcp.close();
writeFileSync(join(results, `${record.at.slice(0, 19).replaceAll(":", "")}-schema-check.json`), JSON.stringify(record, null, 1) + "\n");
console.log(`USD ${record.usage.cost.toFixed(4)}; ${record.requests.filter((r) => r.accepted).length}/${record.requests.length} accepted by the server`);
