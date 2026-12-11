// Probe: are diagnostic plots (caliper profiles of std.find.circle) reachable over MCP
// for a top-level node and for the same node inside a subgraph? Writes
// mcp-session/plot_probe.ovflow.json and reports/results/mcp-plot-probe.json.
import { join } from "node:path";
import { writeFileSync } from "node:fs";
import { showcase, repo, ovPath } from "./common.mjs";
import { Workflow, c, inp, k } from "./wf.mjs";
import { McpClient } from "./mcp-client.mjs";
const w = new Workflow("plot probe", "");
w.input("image_path", "core.string", "", "../cache/visa/extracted/pcb1/Data/Images/Normal/0083.JPG");
w.node("load", "std.image.load", { path: inp("image_path") });
w.node("gray", "std.image.to_grayscale", { image: c("load.image") });
w.node("hole", "std.find.circle", { image: c("gray.image"), region: k({ center: { x: 213.5, y: 352, frame: "image" }, radius: 15 }) });
w.subgraph("nested", "nested", "", (g) => { g.input("image", "core.image", ""); g.node("hole", "std.find.circle", { image: inp("image"), region: k({ center: { x: 213.5, y: 352, frame: "image" }, radius: 15 }) }); g.output("valid", "core.bool", "hole.valid", ""); });
w.op("inner", { call: "nested" }, { image: c("gray.image") });
w.output("valid", "core.bool", "hole.valid", "").output("inner_valid", "core.bool", "inner.valid", "");
w.write(join(showcase, "mcp-session", "plot_probe.ovflow.json"), ovPath);
const mcp = await McpClient.start(join(repo, "target", "release", process.platform === "win32" ? "ov-mcp.exe" : "ov-mcp"), ["--root", showcase, "--profile", "run"], {});
const d = (await mcp.call("open_workflow", { path: "mcp-session/plot_probe.ovflow.json" })).document;
const r = await mcp.call("run_workflow", { document: d, diagnostics: "full" });
const result = { outputs: r.outputs, plots_listed: r.spatial?.plots ?? [], expected: "a plot for node hole (top level) and one for inner/hole (inside the subgraph nested)" };
console.log(JSON.stringify(result.plots_listed));
const p = r.spatial?.plots?.[0];
if (p) result.first_plot = (await mcp.call("plot_output", { document: d, node: p.node, port: p.port, index: 0 })).plot;
writeFileSync(join(showcase, "reports", "results", "mcp-plot-probe.json"), JSON.stringify(result, null, 2) + "\n");
await mcp.close();
