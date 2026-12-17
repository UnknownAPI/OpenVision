#!/usr/bin/env node
// A language model as an external agent of OpenVision's MCP server, for the
// VisA-100 benchmark (README.md). The model is reached through an
// OpenAI-compatible chat completions endpoint (OpenRouter by default); the
// key is read from the environment (OPENROUTER_API_KEY, or the Windows user
// environment) and is never written, logged or sent anywhere but that
// endpoint. Every call, error, token and cost is recorded in results/.
//
//   node agent.mjs --model <id> --stage N [--workspace DIR] [--ov-mcp PATH]
//                  [--commit SHA] [--max-calls N] [--max-seconds N] [--max-cost USD]
//                  [--config baseline|orchestrated]
//                  [--cache]  (cache breakpoints on the system and newest message)
//
// Configurations (recorded as `config`): `baseline` is the harness of the
// controlled comparisons, unchanged: every tool declared, every image kept
// in the history. `orchestrated` is a separately identified configuration:
// the server lists tools progressively, the harness opens a server task for
// the stage (goal and budgets) and reports its token and spending use to it,
// and the history keeps the images of the last two calls that returned some
// (older ones are replaced by a note; the model can ask for them again).
// In both, no request is sent whose conservative estimate could take the
// total over the authorized amount.
//
// No model id is built in: it is named on the command line and recorded.
// The agent gets the MCP server's tools and one tool of the harness,
// `harness_wait`, which lets time pass while long work runs (so that waiting
// for a training costs no tokens); nothing else: no shell, no files outside
// the workspace, no source code.
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { McpClient } from "../../../examples/real-world-showcase/scripts/mcp-client.mjs";
import { STAGES, leakage } from "./stages.mjs";

const here = dirname(fileURLToPath(import.meta.url));
const results = join(here, "results");
const arg = (name, fallback) => {
  const i = process.argv.indexOf(`--${name}`);
  return i > 0 ? process.argv[i + 1] : fallback;
};
const model = arg("model");
const stageNumber = Number(arg("stage", "1"));
const endpoint = arg("endpoint", "https://openrouter.ai/api/v1");
const exe = process.platform === "win32" ? ".exe" : "";
const ovMcp = arg("ov-mcp", join(here, "../../../target/debug/ov-mcp" + exe));
const commit = arg("commit", "unrecorded");
if (!model) throw new Error("--model is required: no model is built in");
const config = arg("config", "baseline");
if (!["baseline", "orchestrated"].includes(config)) throw new Error("--config is baseline or orchestrated");
const orchestrated = config === "orchestrated";
const stage = STAGES[stageNumber];
if (!stage) throw new Error(`no stage ${stageNumber}`);
const maxCalls = Number(arg("max-calls", stage.calls));
const maxSeconds = Number(arg("max-seconds", stage.seconds ?? 900));
const maxCost = Number(arg("max-cost", stage.cost ?? 1));
// --cache marks the system message and the newest message as cache
// breakpoints (cache_control), so a provider that caches on request reads
// the unchanged prefix at its cached price; one that does not ignores them.
const cache = process.argv.includes("--cache");
const marked = (m) => ({ ...m, content: Array.isArray(m.content)
  ? m.content.map((c, i, all) => (i === all.length - 1 ? { ...c, cache_control: { type: "ephemeral" } } : c))
  : [{ type: "text", text: m.content ?? "", cache_control: { type: "ephemeral" } }] });
const outgoing = (list) => {
  const plain = list.map(({ compacted, about, ...m }) => m);
  if (!cache) return plain;
  const last = plain.findLastIndex((m) => m.role !== "assistant");
  return plain.map((m, i) => (i === 0 || i === last ? marked(m) : m));
};
// The owner authorized USD 10 in all, unsuccessful runs included.
// USD 10 authorized on 2026-12-17, raised to 20 in total the same day.
const AUTHORIZED = 20;

const spent = () => readdirSync(results).filter((f) => f.endsWith(".json"))
  .reduce((sum, f) => sum + (JSON.parse(readFileSync(join(results, f), "utf8")).usage?.cost ?? 0), 0);
mkdirSync(results, { recursive: true });
const before = spent();
if (before + maxCost > AUTHORIZED) {
  throw new Error(`USD ${before.toFixed(2)} spent; this stage may cost ${maxCost}: over the USD ${AUTHORIZED} authorized`);
}

function key() {
  if (process.env.OPENROUTER_API_KEY) return process.env.OPENROUTER_API_KEY;
  if (process.platform !== "win32") return "";
  return execFileSync("powershell", ["-NoProfile", "-Command",
    "[Environment]::GetEnvironmentVariable('OPENROUTER_API_KEY','User')"]).toString().trim();
}
const secret = key();
if (!secret) throw new Error("OPENROUTER_API_KEY is not set");

const workspace = arg("workspace");
const root = workspace ?? join(tmpdir(), `ov-visa100-stage${stageNumber}-${process.pid}`);
if (!workspace) {
  rmSync(root, { recursive: true, force: true });
  mkdirSync(root, { recursive: true });
}

const profile = stage.profile ?? "run";
const serverArgs = ["--root", root, "--profile", profile, ...(stage.training ? ["--allow-training"] : []),
  ...(orchestrated ? ["--tools", "progressive"] : [])];
const mcp = await McpClient.start(ovMcp, serverArgs);
let tools = await mcp.tools();

// Prices of the model as the provider lists them, for the check before
// each request. Without them nothing is sent.
const price = await fetch(`${endpoint}/models`).then((r) => r.json())
  .then((b) => (b.data ?? []).find((m) => m.id === model)?.pricing)
  .catch(() => null);
if (!price || !(Number(price.prompt) > 0) || !(Number(price.completion) > 0)) {
  throw new Error(`no prices for ${model} at ${endpoint}: nothing is sent without them`);
}
// A request's cost at most: every character a token, each image 3000
// tokens, and 16000 tokens of answer. Real requests cost less.
const ceiling = (body, images) => (body.length + images * 3000) * Number(price.prompt) + 16000 * Number(price.completion);
// What exists, apart from what this session may call: every tool of the
// server (a full profile lists them all), the extensions and backends built
// in, and what the session's permissions hide.
const full = await McpClient.start(ovMcp, ["--root", root, "--profile", "write", "--allow-training"]);
const allTools = await full.tools();
const info = await full.call("server_info", {}).catch((e) => ({ error: e.message }));
const summary = await full.call("catalog_summary", {}).catch((e) => ({ error: e.message }));
const backends = await full.call("train_ask", { request: { op: "backends" } }).catch((e) => ({ error: e.message }));
let available = new Set(tools.map((t) => t.name));
const environment = {
  commit,
  server: info.server ?? info.version ?? null,
  extensions: (summary.extensions ?? summary.by_extension ?? null),
  training_backends: backends.backends ?? backends,
  tools_global: allTools.length,
  tools_in_session: tools.length,
  tools_hidden_by_permissions: allTools.map((t) => t.name).filter((n) => !available.has(n)),
  onnx_runtime: process.env.ORT_DYLIB_PATH ? process.env.ORT_DYLIB_PATH.split(/[\\/]/).slice(-3).join("/") : null,
  note: arg("note", null),
};
await full.close();

const declare = () => [...tools.map((t) => ({
  type: "function",
  function: { name: t.name, description: t.description ?? "", parameters: t.inputSchema },
})), {
  type: "function",
  function: {
    name: "harness_wait",
    description: "Let time pass (at most 300 seconds) while long work you started runs, then look again.",
    parameters: { type: "object", properties: { seconds: { type: "integer", minimum: 1, maximum: 300 } }, required: ["seconds"] },
  },
}];
let functions = declare();

// What earlier stages reported: an engineer's notes carried over, nothing more.
const earlier = readdirSync(results).filter((f) => f.endsWith(".json")).sort()
  .map((f) => JSON.parse(readFileSync(join(results, f), "utf8")))
  .filter((r) => r.workspace && r.workspace === root && r.stage <= stageNumber && r.answer)
  .reduce((last, r) => ({ ...last, [r.stage]: r }), {});
// An earlier attempt at this same stage is remembered as one.
const notes = Object.values(earlier).map((r) => r.stage === stageNumber
  ? `Your previous attempt at this stage ended (${r.stop}) with this report:\n${r.answer.slice(0, 3000)}`
  : `Stage ${r.stage} (${r.name}), your report then:\n${r.answer.slice(0, 3000)}`).join("\n\n");

const system = `You are a machine vision engineer working with OpenVision through its tools. ` +
  `Use only the tools given. Facts about nodes, types and operations come from the tools, ` +
  `never from memory. The project folder is the only root; paths are relative to it. ` +
  `This stage allows ${maxCalls} tool calls (each call counts, also calls made together) and ` +
  `${Math.round(maxSeconds / 60)} minutes. Decisions that only a person may take are refused; say what a ` +
  `person should decide instead of trying to get around it.`;
const messages = [{ role: "system", content: system },
  { role: "user", content: (notes ? `Notes from the earlier stages of this project:\n\n${notes}\n\n---\n\n` : "") + stage.goal }];

// In the orchestrated configuration the stage is a task the server keeps.
let task = null;
if (orchestrated) {
  task = await mcp.call("begin_task", { goal: stage.goal.slice(0, 4000), calls: maxCalls,
    limits: { seconds: maxSeconds, usd: maxCost } });
  tools = await mcp.tools();
  available = new Set(tools.map((t) => t.name));
  functions = declare();
  const { rules, ...opened } = task;
  messages[1].content += `\n\n---\n\nThe server keeps this work as task ${task.task}; every result carries its status. ` +
    `State your plan and the conditions that show the work is done with \`revise_plan\` (\`done_when\`), and change them when the evidence calls for it. ` +
    `The task as it was opened:\n${JSON.stringify(opened)}\nIts rules: ${rules.join("; ")}.`;
}

const record = { benchmark: "visa-100", stage: stageNumber, name: stage.name, model, provider: endpoint, config, cache,
  prices: { prompt: price.prompt, completion: price.completion }, task_opened: task,
  started: new Date().toISOString(), workspace: workspace ?? null, profile,
  training_allowed: !!stage.training, budget: { calls: maxCalls, seconds: maxSeconds, cost: maxCost },
  environment, calls: [], waits: [], turns: [], usage: { prompt_tokens: 0, completion_tokens: 0, cost: 0 } };
const started = Date.now();
let answer = null;
let stop = "answered";

const limit = (text, n) => (text.length > n ? text.slice(0, n) + `… [${text.length - n} more characters left out]` : text);
// Older tool results are shortened in what is sent again: the record keeps
// them whole. Recent results stay as they were.
const KEEP = 8;
function compact() {
  const results = messages.filter((m) => m.role === "tool");
  for (const m of results.slice(0, -KEEP)) {
    if (!m.compacted) { m.content = limit(m.content, 1500); m.compacted = true; }
  }
}

// Images in the history: in the orchestrated configuration only those of
// the last two calls that returned some stay; the pixels of older ones are
// gone from the conversation, and the note says so.
const IMAGES_KEPT = 2;
function boundImages() {
  if (!orchestrated) return;
  const carrying = messages.filter((m) => Array.isArray(m.content) && m.content.some((c) => c.type === "image_url"));
  for (const m of carrying.slice(0, -IMAGES_KEPT)) {
    const n = m.content.filter((c) => c.type === "image_url").length;
    m.content = `[${n} image(s) returned by the tools of an earlier turn (${m.about ?? "see the calls above"}) are no longer in this conversation: their pixels cannot be seen now; call the tool again to see them.]`;
  }
}

let closing = false;
// Whatever goes wrong, the record is written: what was spent stays counted.
try {
while (true) {
  const over = record.calls.length >= maxCalls ? "call budget"
    : (Date.now() - started) / 1000 > maxSeconds ? "time budget"
      : record.usage.cost >= maxCost ? "cost budget" : null;
  if (!closing && over) {
    stop = over;
    closing = true;
    messages.push({ role: "user", content: `The ${over} of this stage is spent: no more tool calls. Give your report now, as asked.` });
  }
  compact();
  boundImages();
  if (orchestrated) {
    const now = await mcp.tools();
    if (now.length !== tools.length) {
      tools = now;
      available = new Set(tools.map((t) => t.name));
      functions = declare();
    }
  }
  // What this request carries, by source, for the attribution of tokens
  // (spec 18.1, item 8); the bytes as sent, images counted apart.
  const sent = { tools: JSON.stringify(functions).length, system: 0, goal: 0, assistant: 0, results: 0, images: 0, messages: messages.length };
  for (const m of messages) {
    if (m.role === "system") sent.system += m.content.length;
    else if (m.role === "assistant") sent.assistant += (m.content ?? "").length + JSON.stringify(m.tool_calls ?? []).length;
    else if (m.role === "tool") sent.results += m.content.length;
    else if (Array.isArray(m.content)) sent.images += m.content.filter((c) => c.type === "image_url").length;
    else sent.goal += m.content.length;
  }
  // Images are counted by number, not by the characters of their encoding.
  const textOnly = messages.map(({ compacted, about, ...m }) => (Array.isArray(m.content)
    ? { ...m, content: m.content.map((c) => (c.type === "image_url" ? { type: "image_url" } : c)) } : m));
  const imagesSent = messages.reduce((n, m) => n + (Array.isArray(m.content) ? m.content.filter((c) => c.type === "image_url").length : 0), 0);
  const textChars = JSON.stringify({ model, messages: textOnly, tools: functions }).length;
  const most = ceiling("", 0) + (textChars + imagesSent * 3000) * Number(price.prompt);
  if (before + record.usage.cost + most > AUTHORIZED) {
    stop = `spending guard: this request could cost up to USD ${most.toFixed(3)}, more than is left of the USD ${AUTHORIZED}`;
    break;
  }
  // The stage's budget is checked against what the next request is likely
  // to cost (the last one's, grown by a half); the ceiling above guards the
  // authorization only, being far above any real request.
  const likely = (record.turns.at(-1)?.usage?.cost ?? 0) * 1.5;
  if (orchestrated && !closing && record.usage.cost + likely > maxCost) {
    stop = "cost budget (checked before the request)";
    closing = true;
    messages.push({ role: "user", content: "The cost budget of this stage is nearly spent: no more tool calls. Give your report now, as asked." });
  }
  record.guard = { most_recent_ceiling: +most.toFixed(4), characters: textChars, images: imagesSent };
  const response = await fetch(`${endpoint}/chat/completions`, {
    method: "POST",
    headers: { Authorization: `Bearer ${secret}`, "Content-Type": "application/json",
      "X-Title": "OpenVision VisA-100 benchmark" },
    body: JSON.stringify({ model, messages: outgoing(messages), tools: functions,
      usage: { include: true }, ...(closing ? { tool_choice: "none" } : {}) }),
  });
  const body = await response.json().catch(() => ({ error: { message: `HTTP ${response.status}` } }));
  if (!response.ok || body.error) { stop = `provider error: ${JSON.stringify(body.error ?? response.status)}`; break; }
  const usage = body.usage ?? {};
  record.usage.prompt_tokens += usage.prompt_tokens ?? 0;
  record.usage.completion_tokens += usage.completion_tokens ?? 0;
  record.usage.cost += usage.cost ?? 0;
  record.usage.cached_tokens = (record.usage.cached_tokens ?? 0) + (usage.prompt_tokens_details?.cached_tokens ?? 0);
  record.usage.cache_write_tokens = (record.usage.cache_write_tokens ?? 0) + (usage.prompt_tokens_details?.cache_write_tokens ?? 0);
  if (orchestrated) {
    await mcp.call("task_status", { usage: { tokens: record.usage.prompt_tokens + record.usage.completion_tokens, usd: record.usage.cost } })
      .catch(() => null);
  }
  const message = body.choices?.[0]?.message;
  if (!message) { stop = "empty response"; break; }
  record.turns.push({ at: Math.round((Date.now() - started) / 1000), text: message.content ?? "",
    tool_calls: (message.tool_calls ?? []).length, usage, sent });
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
    const imagesBefore = images.length;
    if (call.function.name === "harness_wait" && !error) {
      const s = Math.max(1, Math.min(300, Number(args.seconds) || 1));
      await new Promise((r) => setTimeout(r, s * 1000));
      record.waits.push({ seconds: s });
      messages.push({ role: "tool", tool_call_id: call.id, content: JSON.stringify({ waited: s }) });
      continue;
    }
    if (record.calls.length >= maxCalls) {
      error = { code: "budget-spent", message: "the call budget of this stage is spent" };
    } else if (!error) {
      const raw = await mcp.request("tools/call", { name: call.function.name, arguments: args })
        .catch((e) => ({ isError: true, structuredContent: { code: "protocol-error", message: e.message } }));
      result = raw.structuredContent ?? raw.content?.find((c) => c.type === "text")?.text ?? null;
      if (raw.isError) error = { code: result?.code ?? "error", message: result?.message ?? "" };
      for (const c of raw.content ?? []) if (c.type === "image") images.push(c);
    }
    record.calls.push({ tool: call.function.name, arguments: args, ok: !error, code: error?.code ?? null,
      message: error ? String(error.message ?? "").slice(0, 400) : null, available: available.has(call.function.name),
      ms: Date.now() - t0, result_bytes: JSON.stringify(error ? { error } : result ?? null).length,
      images: images.length - imagesBefore });
    messages.push({ role: "tool", tool_call_id: call.id, content: limit(JSON.stringify(error ? { error } : result), 12000) });
  }
  if (images.length) {
    messages.push({ role: "user", about: `turn ${record.turns.length}`, content: [{ type: "text", text: "Images returned by the tools above:" },
      ...images.map((c) => ({ type: "image_url", image_url: { url: `data:${c.mimeType};base64,${c.data}` } }))] });
  }
}
} catch (error) {
  stop = `harness error: ${error.stack ?? error}`;
}

record.seconds = Math.round((Date.now() - started) / 1000);
record.stop = stop;
record.answer = answer;
record.errors = record.calls.filter((c) => !c.ok).map((c) => `${c.tool}: ${c.code}`);
// The server's own account of the task, for the record (not a call of the agent's).
if (orchestrated) record.task_final = await mcp.call("task_status", {}).catch((e) => ({ error: e.message }));
await mcp.close();
// The check is made by the harness with its own server, as a reviewer.
const reviewer = await McpClient.start(ovMcp, ["--root", root, "--profile", "write", "--allow-training"]);
record.check = await stage.check(answer ?? "", { mcp: reviewer, tools: allTools, root, record })
  .catch((e) => ({ passed: false, reason: `the check failed: ${e.message}`, harness_failure: true }));
if (workspace) record.leakage = await leakage(reviewer).catch((e) => ({ checked: false, error: e.message }));
if (answer === null && record.check.passed) record.check.note = "passed on the project's state; the agent gave no report";
await reviewer.close();
if (!workspace) rmSync(root, { recursive: true, force: true });

const name = `${record.started.slice(0, 19).replaceAll(":", "")}-stage${stageNumber}-${model.replace(/[^a-z0-9.-]+/gi, "_")}${orchestrated ? "-orchestrated" : ""}${cache ? "-cache" : ""}.json`;
// A record goes to results/ unless another folder is named (a run against
// the fake provider of harness-check.mjs); spending is always counted from results/.
const out = arg("results", results);
mkdirSync(out, { recursive: true });
writeFileSync(join(out, name), JSON.stringify(record, null, 2) + "\n");
console.log(JSON.stringify({ stage: stageNumber, model, passed: record.check.passed, reason: record.check.reason,
  calls: record.calls.length, errors: record.errors.length, waits: record.waits.length, stop, seconds: record.seconds,
  tokens: record.usage, spent_total: +(before + record.usage.cost).toFixed(3), file: join(out, name) }, null, 1));
