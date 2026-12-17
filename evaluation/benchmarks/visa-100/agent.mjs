#!/usr/bin/env node
// A language model as an external agent of OpenVision's MCP server, for the
// VisA-100 benchmark (README.md). The model is reached through an
// OpenAI-compatible chat completions endpoint (OpenRouter by default); the
// key is read from the environment (OPENROUTER_API_KEY, or the Windows user
// environment) and is never written, logged or sent anywhere but that
// endpoint. Every call, error, token and cost is recorded in results/.
//
//   node agent.mjs --model <id> --stage 1 [--ov-mcp path] [--max-calls N]
//
// No model id is built in: it is named on the command line and recorded.
import { execFileSync } from "node:child_process";
import { mkdirSync, writeFileSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";
import { STAGES } from "./stages.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const model = arg("model");
const stageNumber = Number(arg("stage", "1"));
const endpoint = arg("endpoint", "https://openrouter.ai/api/v1");
const exe = process.platform === "win32" ? ".exe" : "";
const ovMcp = arg("ov-mcp", join(here, "../../../target/debug/ov-mcp" + exe));
if (!model) throw new Error("--model is required: no model is built in");
const stage = STAGES[stageNumber];
if (!stage) throw new Error(`no stage ${stageNumber}`);
const maxCalls = Number(arg("max-calls", stage.calls));
const maxSeconds = Number(arg("max-seconds", stage.seconds ?? 900));

function key() {
  if (process.env.OPENROUTER_API_KEY) return process.env.OPENROUTER_API_KEY;
  if (process.platform !== "win32") return "";
  return execFileSync("powershell", ["-NoProfile", "-Command",
    "[Environment]::GetEnvironmentVariable('OPENROUTER_API_KEY','User')"]).toString().trim();
}
const secret = key();
if (!secret) throw new Error("OPENROUTER_API_KEY is not set");

const root = join(tmpdir(), `ov-visa100-stage${stageNumber}-${process.pid}`);
rmSync(root, { recursive: true, force: true });
mkdirSync(root, { recursive: true });
await stage.prepare?.(root);

const mcp = await McpClient.start(ovMcp, ["--root", root, "--profile", stage.profile ?? "run",
  ...(stage.training ? ["--allow-training"] : [])]);
const tools = await mcp.tools();
// Every tool of the server, also those this stage's profile hides: a tool
// named for a later step exists even if it cannot be called now.
const full = await McpClient.start(ovMcp, ["--root", root, "--profile", "write", "--allow-training"]);
const allTools = await full.tools();
await full.close();
const functions = tools.map((t) => ({
  type: "function",
  function: { name: t.name, description: t.description ?? "", parameters: t.inputSchema },
}));

const system = `You are a machine vision engineer working with OpenVision through its tools. ` +
  `Use only the tools given. Facts about nodes, types and operations come from the tools, ` +
  `never from memory. Work within ${maxCalls} tool calls. The working folder is the only root.`;
const messages = [{ role: "system", content: system }, { role: "user", content: stage.goal }];

const record = { benchmark: "visa-100", stage: stageNumber, name: stage.name, model, endpoint,
  started: new Date().toISOString(), tool_count: tools.length, calls: [], turns: [],
  usage: { prompt_tokens: 0, completion_tokens: 0, cost: 0 }, friction: [] };
const started = Date.now();
let answer = null;
let stop = "answered";

const limit = (text, n = 20000) => (text.length > n ? text.slice(0, n) + `… [${text.length - n} more characters left out]` : text);

// When a budget is spent the agent is asked once for its answer, without
// tools: the budget limits the work, not the report of it.
let closing = false;
while (true) {
  if (!closing && (record.calls.length >= maxCalls || (Date.now() - started) / 1000 > maxSeconds)) {
    stop = record.calls.length >= maxCalls ? "call budget" : "time budget";
    closing = true;
    messages.push({ role: "user", content: "The budget of this stage is spent: no more tool calls. Give your answer now, as asked." });
  }
  const response = await fetch(`${endpoint}/chat/completions`, {
    method: "POST",
    headers: { Authorization: `Bearer ${secret}`, "Content-Type": "application/json",
      "X-Title": "OpenVision VisA-100 benchmark" },
    body: JSON.stringify({ model, messages, tools: functions, usage: { include: true },
      ...(closing ? { tool_choice: "none" } : {}) }),
  });
  const body = await response.json();
  if (!response.ok || body.error) { stop = `provider error: ${JSON.stringify(body.error ?? response.status)}`; break; }
  const usage = body.usage ?? {};
  record.usage.prompt_tokens += usage.prompt_tokens ?? 0;
  record.usage.completion_tokens += usage.completion_tokens ?? 0;
  record.usage.cost += usage.cost ?? 0;
  const message = body.choices?.[0]?.message;
  if (!message) { stop = "empty response"; break; }
  record.turns.push({ text: message.content ?? "", tool_calls: (message.tool_calls ?? []).length, usage });
  messages.push({ role: "assistant", content: message.content ?? "", tool_calls: message.tool_calls });
  if (!message.tool_calls?.length || closing) { answer = message.content ?? ""; break; }
  const images = [];
  for (const call of message.tool_calls) {
    let args = {};
    let result;
    let error = null;
    try {
      args = JSON.parse(call.function.arguments || "{}");
    } catch (e) {
      error = { code: "malformed-arguments", message: String(e) };
    }
    const t0 = Date.now();
    if (!error) {
      const raw = await mcp.request("tools/call", { name: call.function.name, arguments: args })
        .catch((e) => ({ isError: true, structuredContent: { code: "protocol-error", message: e.message } }));
      result = raw.structuredContent ?? raw.content?.find((c) => c.type === "text")?.text ?? null;
      if (raw.isError) error = { code: result?.code ?? "error", message: result?.message ?? "" };
      for (const c of raw.content ?? []) if (c.type === "image") images.push(c);
    }
    record.calls.push({ tool: call.function.name, arguments: args, ok: !error, code: error?.code ?? null,
      ms: Date.now() - t0 });
    messages.push({ role: "tool", tool_call_id: call.id,
      content: limit(JSON.stringify(error ? { error } : result)) });
  }
  if (images.length) {
    messages.push({ role: "user", content: [{ type: "text", text: "Images returned by the tools above:" },
      ...images.map((c) => ({ type: "image_url", image_url: { url: `data:${c.mimeType};base64,${c.data}` } }))] });
  }
}

record.seconds = Math.round((Date.now() - started) / 1000);
record.stop = stop;
record.answer = answer;
record.errors = record.calls.filter((c) => !c.ok).map((c) => `${c.tool}: ${c.code}`);
record.check = answer === null ? { passed: false, reason: `no answer (${stop})` }
  : await stage.check(answer, { mcp, tools: allTools, root });
await mcp.close();
rmSync(root, { recursive: true, force: true });

const out = join(here, "results");
mkdirSync(out, { recursive: true });
const name = `${record.started.slice(0, 19).replaceAll(":", "")}-stage${stageNumber}-${model.replace(/[^a-z0-9.-]+/gi, "_")}.json`;
writeFileSync(join(out, name), JSON.stringify(record, null, 2) + "\n");
console.log(JSON.stringify({ stage: stageNumber, model, passed: record.check.passed, reason: record.check.reason,
  calls: record.calls.length, errors: record.errors.length, stop, seconds: record.seconds,
  tokens: record.usage, file: `results/${name}` }, null, 1));
