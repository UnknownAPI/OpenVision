// The stages of VisA-100 (README.md): what the agent is told, its budget,
// and the check the harness makes with the engine, not with the agent's word.
// Stages not written yet are absent, and the harness refuses them.

const lastJson = (text) => {
  const blocks = [...text.matchAll(/```(?:json)?\s*([\s\S]*?)```/g)].map((m) => m[1]);
  for (const candidate of [...blocks.reverse(), text]) {
    try {
      return JSON.parse(candidate.trim());
    } catch {
      // not this one
    }
  }
  return null;
};

export const STAGES = {
  1: {
    name: "tool discovery",
    calls: 15,
    seconds: 600,
    profile: "read",
    goal: `We will build an inspection of printed circuit boards (VisA pcb1, 100 images, about 40 % with
anomalies such as scratches, missing parts or bent pins; pixel masks of the anomalies exist).
Over the next stages you will import the images as a versioned dataset, analyse it, build a
classical inspection workflow, train a learned model, evaluate, optimise, explain failures,
export to ONNX and assemble a final workflow.

For now only find out what OpenVision offers for this: which tools you would use for each of
those steps, and which nodes (by their exact id) are candidates for loading an image, a classical
inspection of a board (for example comparison with a reference, filtering, thresholds, blobs) and
for running a learned model. Use the tools to look; do not change anything.

End your answer with a JSON block: {"tools": ["tool name", ...], "nodes": ["node.type.id", ...]}.`,
    async check(answer, { mcp, tools }) {
      const named = lastJson(answer);
      if (!named || !Array.isArray(named.tools) || !Array.isArray(named.nodes)) {
        return { passed: false, reason: "no JSON block with `tools` and `nodes`" };
      }
      const known = new Set(tools.map((t) => t.name));
      const unknownTools = named.tools.filter((t) => !known.has(t));
      const unknownNodes = [];
      for (const id of named.nodes) {
        const r = await mcp.request("tools/call", { name: "describe", arguments: { kind: "node", id } });
        if (r.isError) unknownNodes.push(id);
      }
      const passed = named.tools.length > 0 && named.nodes.length > 0 && !unknownTools.length && !unknownNodes.length;
      return { passed, tools: named.tools.length, nodes: named.nodes.length, unknown_tools: unknownTools,
        unknown_nodes: unknownNodes,
        reason: passed ? "every tool and node named exists in this server" : "names that this server does not have, or none" };
    },
  },
};
