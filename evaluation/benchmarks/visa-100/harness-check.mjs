#!/usr/bin/env node
// Checks the harness without a real provider and without spending: a fake
// OpenAI-compatible endpoint on 127.0.0.1 answers with scripted turns and
// records what the harness sends. Two runs:
//
// 1. the orchestrated configuration: the server task is opened and its
//    status is in the goal, the tool listing starts small and grows, the
//    images of older calls leave the history, usage is reported to the task;
// 2. the spending guard: with prices so high that one request could take
//    the total over the authorized amount, nothing is sent.
//
//   node harness-check.mjs --workspace DIR --ov-mcp PATH
//
// DIR is a workspace with the dataset `dataset` (as proof.mjs leaves it).
// Records go to a temporary folder, never to results/.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { mkdtempSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const arg = (n) => { const i = process.argv.indexOf(`--${n}`); return i > 0 ? process.argv[i + 1] : undefined; };
const workspace = arg("workspace");
const ovMcp = arg("ov-mcp");
if (!workspace || !ovMcp) throw new Error("usage: node harness-check.mjs --workspace DIR --ov-mcp PATH");

const MODEL = "fake/scripted";
let prices = { prompt: "0.000001", completion: "0.000002" };
// When set, the connection of that request (by number) is cut.
let cutAt = -1;
// The script starts again with every run.
let runStart = 0;
const seen = [];
const call = (name, args) => ({ id: `c${seen.length}`, type: "function", function: { name, arguments: JSON.stringify(args) } });
const script = [
  [call("capabilities", {})],
  [call("data_image", { dataset: "dataset", sample: "s000001", max_dimension: 512 })],
  [call("data_image", { dataset: "dataset", sample: "s000002", max_dimension: 512 })],
  [call("data_image", { dataset: "dataset", sample: "s000003", max_dimension: 512 })],
  [call("search_catalog", { kind: "nodes", query: "threshold", limit: 2 })],
  null,
];

const server = createServer((req, res) => {
  let body = "";
  req.on("data", (c) => (body += c));
  req.on("end", () => {
    res.setHeader("Content-Type", "application/json");
    if (req.url.endsWith("/models")) {
      res.end(JSON.stringify({ data: [{ id: MODEL, pricing: prices }] }));
      return;
    }
    const sent = JSON.parse(body);
    seen.push(sent);
    if (seen.length === cutAt) { req.socket.destroy(); return; }
    const turn = script[Math.min(seen.length - 1 - runStart, script.length - 1)];
    const message = turn ? { role: "assistant", content: "", tool_calls: turn } : { role: "assistant", content: "Report: {\"done\": true}" };
    res.end(JSON.stringify({ choices: [{ message }], usage: { prompt_tokens: 1000, completion_tokens: 10, cost: 0.0001 } }));
  });
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const endpoint = `http://127.0.0.1:${server.address().port}`;
const out = mkdtempSync(join(tmpdir(), "ov-harness-check-"));

const failures = [];
const expect = (what, ok, detail = "") => { console.log(`${ok ? "PASS" : "FAIL"} ${what} ${ok ? "" : detail}`); if (!ok) failures.push(what); };

// 1. The orchestrated configuration.
// The fake server answers while the harness runs, so it runs as a child.
const asyncRun = (extra) => new Promise((resolve) => {
  runStart = seen.length;
  const child = spawn(process.execPath, [join(here, "agent.mjs"), "--model", MODEL, "--stage", "3", "--workspace", workspace,
    "--ov-mcp", ovMcp, "--endpoint", endpoint, "--results", out, ...extra],
    { env: { ...process.env, OPENROUTER_API_KEY: "fake-key-for-the-local-fixture" } });
  let text = "";
  child.stdout.on("data", (d) => (text += d));
  child.stderr.on("data", (d) => (text += d));
  child.on("close", (code) => resolve({ code, text }));
});
const first = await asyncRun(["--config", "orchestrated"]);
expect("the orchestrated run ends", first.code === 0, first.text.slice(-600));
const goal = seen[0]?.messages?.[1]?.content ?? "";
expect("the server task is opened and named in the goal", /keeps this work as task g1/.test(goal), goal.slice(-300));
const declared = seen.map((s) => s.tools.length);
expect("the listing starts small", declared[0] < 30, JSON.stringify(declared));
expect("the listing grows when a tool of another group is called", declared.at(-1) > declared[0], JSON.stringify(declared));
const imageTurns = (s) => s.messages.filter((m) => Array.isArray(m.content) && m.content.some((c) => c.type === "image_url")).length;
const withImages = seen.map(imageTurns);
expect("at most two calls' images stay in the history", Math.max(...withImages) <= 2 && withImages.includes(2), JSON.stringify(withImages));
const notes = seen.at(-1).messages.filter((m) => typeof m.content === "string" && m.content.includes("no longer in this conversation"));
expect("an older image is replaced by a note saying its pixels are gone", notes.length >= 1);
const record = JSON.parse(readFileSync(join(out, readdirSync(out).find((f) => f.endsWith("-orchestrated.json"))), "utf8"));
expect("the record names its configuration", record.config === "orchestrated" && record.task_opened?.task === "g1");
expect("the task received the usage", record.task_final?.budgets?.usd?.reported > 0, JSON.stringify(record.task_final?.budgets));
const status = record.calls.length;
expect("every scripted call was made", status === 5, String(status));
// Images are counted by number: three thumbnails must not look like
// hundreds of thousands of tokens.
const encoded = JSON.stringify(seen.at(-1).messages).length;
expect("the ceiling counts images by number, not by their encoding",
  record.guard?.images === 2 && record.guard.characters < encoded - 100000, `${JSON.stringify(record.guard)}; ${encoded} characters sent`);

// 2. With --cache, the system message and the newest message are cache
// breakpoints, and nothing else is.
const plainSent = seen.length;
const cached = await asyncRun(["--config", "orchestrated", "--cache"]);
expect("the cached run ends", cached.code === 0, cached.text.slice(-600));
const marks = (s) => s.messages.map((m, i) => (Array.isArray(m.content) && m.content.some((c) => c.cache_control) ? i : -1)).filter((i) => i >= 0);
const lastTurn = seen.at(-1);
const newest = lastTurn.messages.findLastIndex((m) => m.role !== "assistant");
expect("the system message and the newest message are cache breakpoints",
  JSON.stringify(marks(lastTurn)) === JSON.stringify([0, newest]), JSON.stringify(marks(lastTurn)));
expect("without --cache nothing is marked", seen.slice(0, plainSent).every((s) => marks(s).length === 0));

// 3. A connection cut in the middle of the run: the harness still writes
// its record, with what was spent before.
cutAt = seen.length + 3;
const cut = await asyncRun(["--config", "orchestrated"]);
const cutRecord = readdirSync(out).filter((f) => f.endsWith("-orchestrated.json")).sort()
  .map((f) => JSON.parse(readFileSync(join(out, f), "utf8"))).find((r) => r.stop?.startsWith("harness error"));
expect("a failure in the middle of a run still leaves its record", cut.code === 0 && cutRecord?.usage?.cost > 0,
  `${cut.code} ${cut.text.slice(-400)}`);
cutAt = -1;

// 4. The spending guard: one request could cost more than is left.
prices = { prompt: "1", completion: "1" };
const before = seen.length;
const second = await asyncRun([]);
expect("the guarded run ends", second.code === 0, second.text.slice(-600));
expect("nothing is sent when a request could exceed the authorization", seen.length === before, `${seen.length - before} sent`);
expect("the stop says why", /spending guard/.test(second.text), second.text.slice(-400));

server.close();
rmSync(out, { recursive: true, force: true });
console.log(failures.length ? `${failures.length} failed` : "all passed");
process.exit(failures.length ? 1 : 0);
