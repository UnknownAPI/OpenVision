// A minimal MCP client over stdio (newline-delimited JSON-RPC 2.0) for
// driving `ov-mcp` from scripts: the showcase's MCP sessions use it, so
// every step an agent takes is reproducible and recorded.
//
//   import { McpClient } from "./mcp-client.mjs";
//   const mcp = await McpClient.start(ovMcpPath, ["--root", root, "--profile", "write"]);
//   const info = await mcp.call("server_info", {});
//   await mcp.close();
//
// `call` returns the tool's structuredContent and throws McpToolError
// (with the server's stable `code`) when the tool reports isError. Image
// content blocks are returned in `lastImages` (base64 PNG).
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

export class McpToolError extends Error {
  constructor(tool, content) {
    super(`${tool}: ${content?.code ?? "error"}: ${content?.message ?? JSON.stringify(content)}`);
    this.code = content?.code;
    this.content = content;
  }
}

export class McpClient {
  static async start(command, args, { log } = {}) {
    const client = new McpClient(command, args, log);
    await client.request("initialize", {
      protocolVersion: "2025-11-25",
      capabilities: {},
      clientInfo: { name: "openvision-showcase", version: "1.0.0" },
    });
    client.notify("notifications/initialized", {});
    return client;
  }

  constructor(command, args, log) {
    this.child = spawn(command, args, { stdio: ["pipe", "pipe", "pipe"] });
    this.nextId = 1;
    this.pending = new Map();
    this.transcript = [];
    this.lastImages = [];
    this.log = log;
    this.stderr = "";
    this.child.stderr.on("data", (d) => (this.stderr += d));
    createInterface({ input: this.child.stdout }).on("line", (line) => {
      if (!line.trim()) return;
      const message = JSON.parse(line);
      const waiter = this.pending.get(message.id);
      if (waiter) {
        this.pending.delete(message.id);
        if (message.error) waiter.reject(new Error(`${message.error.code}: ${message.error.message}`));
        else waiter.resolve(message.result);
      }
    });
    this.child.on("exit", (code) => {
      for (const w of this.pending.values()) w.reject(new Error(`ov-mcp exited (${code}): ${this.stderr}`));
      this.pending.clear();
    });
  }

  request(method, params) {
    const id = this.nextId++;
    const line = JSON.stringify({ jsonrpc: "2.0", id, method, params });
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.child.stdin.write(line + "\n");
    });
  }

  notify(method, params) {
    this.child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n");
  }

  async tools() {
    return (await this.request("tools/list", {})).tools;
  }

  async call(name, args = {}) {
    const started = performance.now();
    const result = await this.request("tools/call", { name, arguments: args });
    const ms = performance.now() - started;
    const structured = result.structuredContent;
    this.lastImages = (result.content ?? []).filter((c) => c.type === "image").map((c) => c.data);
    const bytes = JSON.stringify(result).length;
    this.transcript.push({ tool: name, arguments: args, ok: !result.isError, ms: Math.round(ms), response_bytes: bytes,
      code: result.isError ? structured?.code : undefined });
    if (this.log) this.log(`${result.isError ? "✗" : "✓"} ${name} (${Math.round(ms)} ms, ${bytes} B)${result.isError ? ` ${structured?.code}: ${structured?.message}` : ""}`);
    if (result.isError) throw new McpToolError(name, structured);
    return structured;
  }

  async close() {
    this.child.stdin.end();
    await new Promise((resolve) => this.child.on("close", resolve));
  }
}
