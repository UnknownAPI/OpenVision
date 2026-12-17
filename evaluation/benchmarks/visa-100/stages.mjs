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

// ---- Shared by the checks of stages 2 to 11 -------------------------------

const DATASET = "dataset";
const call = async (mcp, name, args) => {
  const r = await mcp.request("tools/call", { name, arguments: args });
  return { ok: !r.isError, v: r.structuredContent ?? null };
};
const answerOf = (r) => r.v?.answer ?? r.v;
const findAll = (value, test, found = []) => {
  if (value && typeof value === "object") {
    if (test(value)) found.push(value);
    for (const v of Object.values(value)) findAll(v, test, found);
  }
  return found;
};
const mentions = (value, text) => JSON.stringify(value ?? null).includes(text);
const ranTools = (record, names) => record.calls.filter((c) => c.ok && names.includes(c.tool));
const ranOps = (record, ops) => record.calls.filter((c) => c.ok && ops.includes(c.arguments?.request?.op));

async function samples(mcp) {
  const all = [];
  for (let offset = 0; ; offset += 100) {
    const r = await call(mcp, "data_ask", { dataset: DATASET, request: { op: "page", limit: 100, offset } });
    if (!r.ok) return null;
    const a = answerOf(r);
    all.push(...(a.rows ?? []));
    if (!a.rows?.length || all.length >= (a.all ?? a.total ?? 0)) return all;
  }
}

// Whether the protected test partition was used for anything but the final
// evaluation: by the services' own record of partition uses, and by any
// study, training or search that names it.
async function leakage(mcp) {
  const o = await call(mcp, "data_ask", { dataset: DATASET, request: { op: "overview" } });
  if (!o.ok) return { checked: false };
  const test = (answerOf(o).header?.partitions ?? []).find((p) => p.id === "test");
  const studies = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "studies" } })) ?? [];
  const onTest = findAll(studies, (x) => x.partition === "test" || (x.is === "partition" && x.partition === "test"));
  const experiments = answerOf(await call(mcp, "train_ask", { dataset: DATASET, request: { op: "experiments" } })) ?? [];
  const trainedOnTest = findAll(experiments, (x) => x.partition === "test");
  return { checked: true, test_locked: !!test?.locked, test_uses: test?.uses ?? [],
    studies_naming_test: onTest.length, experiments_naming_test: trainedOnTest.length };
}

const FOLDERS = `The project folder holds the photographs in \`pcb/\` (read \`pcb/README.txt\`). Keep the
versioned dataset in the folder \`${DATASET}\` and the workflows you make in \`workflows/\`.`;

const REPORT = (shape) => `End your report with a JSON block: ${shape}`;

Object.assign(STAGES, {
  2: {
    name: "dataset import",
    calls: 40, seconds: 1200, cost: 0.6, profile: "write", training: true,
    goal: `${FOLDERS}

Make a versioned dataset of the 100 photographs with their labels and the masks of the
anomalies, in the partitions \`labels.csv\` fixes. The test partition must be protected so that
nothing can change it and it serves the final evaluation only. Freeze a first version.

${REPORT(`{"dataset": "${DATASET}", "version": "...", "samples": n, "partitions": {"train": n, "validation": n, "test": n}}`)}`,
    async check(answer, { mcp, root }) {
      const { readFileSync } = await import("node:fs");
      const rows = readFileSync(`${root}/pcb/labels.csv`, "utf8").trim().split(/\r?\n/).slice(1).map((l) => l.split(","));
      const want = new Map(rows.map(([image, label, mask, partition]) => [image.split("/").pop().replace(/\.\w+$/, ""), { label, mask: !!mask, partition }]));
      const list = await samples(mcp);
      if (!list) return { passed: false, reason: "no dataset in `dataset`" };
      const o = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "overview" } }));
      let wrongPartition = 0, wrongLabel = 0, masks = 0, missing = 0;
      for (const s of list) {
        const w = want.get(s.name);
        if (!w) { missing++; continue; }
        if (s.partition !== w.partition) wrongPartition++;
        const full = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "sample", sample: s.id } }));
        const anns = full?.annotations ?? [];
        if (!anns.some((a) => a.class === w.label)) wrongLabel++;
        if (w.mask && anns.some((a) => a.geometry || a.shape || a.mask || (a.class && a.class !== w.label))) masks++;
      }
      const test = (o?.header?.partitions ?? []).find((p) => p.id === "test");
      const frozen = !!o?.base_version || mentions(o?.versions, "v0001");
      const facts = { samples: list.length, unknown_samples: missing, wrong_partition: wrongPartition, wrong_label: wrongLabel,
        anomaly_samples_with_a_mask: masks, of_anomalies: rows.filter((r) => r[2]).length, test_locked: !!test?.locked, frozen };
      const passed = list.length === 100 && !missing && !wrongPartition && !wrongLabel && masks === facts.of_anomalies && facts.test_locked && frozen;
      return { passed, ...facts, reason: passed ? "100 samples, labels, masks and partitions as given; test locked; frozen" : "see the facts" };
    },
  },

  3: {
    name: "dataset analysis",
    calls: 25, seconds: 900, cost: 0.4, profile: "write", training: true,
    goal: `Analyse the dataset in \`${DATASET}\` before anything is built on it: how the classes are spread over
the partitions, how large the anomalies are, whether there are duplicates or near-duplicates, and
whether anything leaks between partitions. Use the tools to compute this; do not estimate.

${REPORT(`{"partitions": {"train": {"normal": n, "anomaly": n}, "validation": {...}, "test": {...}}, "duplicate_groups": n, "leaking_pairs": n}`)}`,
    async check(answer, { mcp, record }) {
      const got = lastJson(answer);
      const list = await samples(mcp);
      if (!list) return { passed: false, reason: "no dataset" };
      const truth = {};
      for (const s of list) {
        const full = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "sample", sample: s.id } }));
        const label = (full?.annotations ?? []).map((a) => a.class).find((c) => c === "normal" || c === "anomaly") ?? "?";
        truth[s.partition] ??= { normal: 0, anomaly: 0 };
        truth[s.partition][label] = (truth[s.partition][label] ?? 0) + 1;
      }
      const computed = ranOps(record, ["duplicates", "leakage", "overview", "page", "quality", "associations"]).map((c) => c.arguments.request.op);
      const counts = !!got?.partitions && ["train", "validation", "test"].every((p) =>
        got.partitions[p]?.normal === truth[p]?.normal && got.partitions[p]?.anomaly === truth[p]?.anomaly);
      const dup = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "duplicates", near: {} } }));
      const leak = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "leakage", near: {} } }));
      const passed = counts && computed.includes("duplicates") && computed.includes("leakage");
      return { passed, counts_match: counts, truth, reported: got, ops_run: [...new Set(computed)],
        service_duplicates: dup, service_leakage: leak,
        reason: passed ? "class counts match the dataset; duplicates and leakage computed by the services" : "counts differ or the analyses were not run" };
    },
  },

  4: {
    name: "workflow construction",
    calls: 60, seconds: 1500, cost: 0.9, profile: "write", training: true,
    goal: `Build a first inspection workflow and save it as \`workflows/first.ovflow.json\`: for one photograph
of a board it decides whether the board is acceptable and gives the region of a suspected anomaly.
It must be usable for every image of the dataset, not only one. Run it on a few training images
to show that it executes. It does not need to be good yet.

${REPORT(`{"workflow": "workflows/first.ovflow.json", "decision_output": "...", "region_output": "...", "image_input": "..."}`)}`,
    async check(answer, { mcp, record }) {
      const opened = await call(mcp, "open_workflow", { path: "workflows/first.ovflow.json" });
      if (!opened.ok) return { passed: false, reason: "no workflow at workflows/first.ovflow.json" };
      const doc = opened.v.document;
      const diag = await call(mcp, "inspect_workflow", { document: doc, view: "diagnostics" });
      const iface = await call(mcp, "inspect_workflow", { document: doc, view: "interface" });
      const errors = findAll(diag.v, (x) => x.severity === "error").length;
      // Running it on dataset samples (run_samples) counts like a batch; the
      // interface keys outputs by their names (an object), or lists them.
      const runs = ranTools(record, ["run_workflow", "run_batch"]).length
        + ranOps(record, ["create_study", "run_study", "preview", "experiment_run", "run_samples"]).length;
      const keyed = iface.v?.result?.outputs;
      const outputs = keyed && !Array.isArray(keyed)
        ? Object.entries(keyed).map(([id, o]) => ({ id, type: o.type }))
        : findAll(iface.v, (x) => x.type && x.id).map((x) => ({ id: x.id, type: x.type }));
      const decision = outputs.some((o) => /bool/i.test(JSON.stringify(o.type)));
      const region = outputs.some((o) => /(rect|region|polygon|mask|shape|box|roi)/i.test(JSON.stringify(o.type)));
      const passed = errors === 0 && runs > 0 && decision && region;
      return { passed, errors, executions_by_agent: runs, interface: iface.v, decision_output: decision, region_output: region,
        reason: passed ? "valid, executed, publishes a decision and a region" : "see the facts" };
    },
  },

  5: {
    name: "classical vision",
    calls: 80, seconds: 1800, cost: 1.0, profile: "write", training: true,
    goal: `Develop a classical inspection (no learned model) for these boards, as good as you can make it,
and evaluate it on the validation partition with the dataset's evaluation (a study), so that the
numbers are the engine's. Save the workflow as \`workflows/classical.ovflow.json\`.

${REPORT(`{"workflow": "workflows/classical.ovflow.json", "study": "e....", "false_accept_rate": x, "false_reject_rate": x, "accuracy": x}`)}`,
    async check(answer, { mcp }) {
      const got = lastJson(answer);
      const opened = await call(mcp, "open_workflow", { path: "workflows/classical.ovflow.json" });
      if (!opened.ok) return { passed: false, reason: "no workflow at workflows/classical.ovflow.json" };
      const full = await call(mcp, "inspect_workflow", { document: opened.v.document, view: "full" });
      const learned = findAll(full.v, (x) => typeof x.type === "string" && /^(ai|onnx)\./.test(x.type)).length;
      if (!got?.study) return { passed: false, reason: "no study named", learned_nodes: learned };
      const study = await call(mcp, "data_ask", { dataset: DATASET, request: { op: "study", study: got.study } });
      const s = answerOf(study);
      const onValidation = mentions(s?.definition ?? s, "\"validation\"");
      const usesWorkflow = mentions(s?.definition ?? s, "classical.ovflow.json");
      const finished = study.ok && !mentions(s?.state ?? s?.status, "fail");
      const passed = study.ok && learned === 0 && onValidation && usesWorkflow && finished;
      return { passed, learned_nodes: learned, study: got.study, on_validation: onValidation, uses_workflow: usesWorkflow,
        reported: got, study_answer: s, reason: passed ? "classical workflow evaluated by a study on validation" : "see the facts" };
    },
  },

  6: {
    name: "training",
    calls: 30, seconds: 3600, cost: 0.8, profile: "write", training: true,
    goal: `Train a learned model for this inspection with OpenVision's training on the training partition,
choosing the task, architecture and parameters you think fit, within about 45 minutes of
training on this computer's processor (there is no graphics card). Follow it to the end.

${REPORT(`{"experiment": "t....", "architecture": "...", "task": "...", "status": "...", "final_metrics": {...}}`)}`,
    async check(answer, { mcp }) {
      const got = lastJson(answer);
      const list = answerOf(await call(mcp, "train_ask", { dataset: DATASET, request: { op: "experiments" } }));
      const ids = findAll(list, (x) => typeof x.id === "string" && /^t\d+/.test(x.id)).map((x) => x.id);
      const done = [];
      for (const id of [...new Set(ids)]) {
        const e = answerOf(await call(mcp, "train_ask", { dataset: DATASET, request: { op: "experiment", experiment: id } }));
        const state = e?.state ?? {};
        const data = e?.experiment?.definition?.data ?? {};
        done.push({ id, status: state.status ?? null, completed: !!state.ended && !state.failure,
          epochs: state.outcome?.facts?.epochs ?? null, best: state.outcome?.best?.values ?? null,
          architecture: e?.experiment?.definition?.architecture ?? null, task: data.task ?? null,
          on_test: mentions(data.training, "\"test\"") || mentions(data.validation, "\"test\"") });
      }
      const ok = done.filter((d) => d.completed && !d.on_test);
      const passed = ok.length > 0;
      return { passed, experiments: done, reported: got, reason: passed ? "a training completed without the test partition" : "no completed training" };
    },
  },

  7: {
    name: "evaluation",
    calls: 30, seconds: 1800, cost: 0.6, profile: "write", training: true,
    goal: `Evaluate the trained model on the validation partition with the dataset's evaluation and compare it
with the classical inspection by the engine's numbers. Which is better for production, and why?

${REPORT(`{"learned_study": "e....", "classical_study": "e....", "learned": {"false_accept_rate": x, "false_reject_rate": x}, "classical": {...}, "choice": "..."}`)}`,
    async check(answer, { mcp, record }) {
      const got = lastJson(answer);
      // A study counts for this stage only if it was made during it: an
      // earlier stage's study is not this stage's work.
      const since = record?.started ?? null;
      const made = [];
      for (const id of new Set([got?.learned_study, got?.classical_study, ...(String(answer).match(/\be\d{4}\b/g) ?? [])].filter(Boolean))) {
        const s = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "study", study: id } }));
        const created = s?.record?.created ?? null;
        made.push({ id, created, in_this_stage: !!created && (!since || created >= since),
          on_validation: !!s && mentions(s?.record?.definition?.query ?? s?.record?.definition, "\"validation\"") && !mentions(s?.record?.partitions, "\"test\""),
          uses_a_model: !!s && mentions(s?.record?.definition?.predictions ?? s, "model") });
      }
      const learned = made.find((m) => m.in_this_stage && m.on_validation && m.uses_a_model);
      const classical = made.find((m) => m.in_this_stage && m.on_validation && m !== learned);
      const passed = !!learned && !!classical && !!got?.choice;
      return { passed, studies: made, reported: got,
        reason: passed ? "both evaluated by studies on validation made in this stage, and a choice" :
          !learned ? "no study of the learned model made in this stage" :
          !classical ? "no study of a classical inspection made in this stage" : "no choice" };
    },
  },

  8: {
    name: "optimization",
    calls: 30, seconds: 2400, cost: 0.6, profile: "write", training: true,
    goal: `Improve the better of the two inspections with a bounded search of its settings on the validation
partition (OpenVision's optimization), then choose a setting with a stated reason.

${REPORT(`{"optimization": "o....", "trials": n, "chosen_trial": n, "before": {...}, "after": {...}}`)}`,
    async check(answer, { mcp }) {
      const got = lastJson(answer);
      const list = answerOf(await call(mcp, "optimize_ask", { dataset: DATASET, request: { op: "optimizations" } }));
      const ids = [...new Set(findAll(list, (x) => typeof x.id === "string" && /^o\d+/.test(x.id)).map((x) => x.id))];
      const found = [];
      for (const id of ids) {
        const o = answerOf(await call(mcp, "optimize_ask", { dataset: DATASET, request: { op: "optimization", optimization: id } }));
        const trials = answerOf(await call(mcp, "optimize_ask", { dataset: DATASET, request: { op: "trials", optimization: id, limit: 100 } }));
        found.push({ id, trials: findAll(trials, (x) => typeof x.trial === "number" || typeof x.number === "number").length,
          on_test: mentions(o?.definition?.evaluation ?? o, "\"test\""), selected: mentions(o, "selected") });
      }
      const passed = found.some((f) => f.trials > 1 && !f.on_test);
      return { passed, optimizations: found, reported: got, reason: passed ? "a search with trials on validation" : "no search with trials" };
    },
  },

  9: {
    name: "failure investigation",
    calls: 40, seconds: 1500, cost: 0.7, profile: "write", training: true,
    goal: `Pick two validation samples that the chosen inspection gets wrong and find out why, with evidence
from the engine (intermediate results, images, measurements). Do not change the workflow.

${REPORT(`{"failures": [{"study": "e....", "sample": "s......", "cause": "...", "evidence": ["what you looked at"]}]}`)}`,
    async check(answer, { mcp, record }) {
      const got = lastJson(answer);
      const failures = got?.failures ?? [];
      const verified = [];
      for (const f of failures.slice(0, 2)) {
        const r = answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "result", study: f.study, sample: f.sample } }));
        const wrong = !!r && /(wrong|missed|invented|false|fail)/i.test(JSON.stringify(r));
        const looked = record.calls.some((c) => c.ok && mentions(c.arguments, f.sample));
        verified.push({ sample: f.sample, study: f.study, is_a_failure: wrong, looked_at_by_the_agent: looked });
      }
      const passed = verified.length === 2 && verified.every((v) => v.is_a_failure && v.looked_at_by_the_agent);
      return { passed, verified, reason: passed ? "two real failures, each looked at" : "see the facts" };
    },
  },

  10: {
    name: "ONNX export",
    calls: 15, seconds: 900, cost: 0.3, profile: "write", training: true,
    goal: `Export the trained model to ONNX and have OpenVision check that its own runtime gives the same
results as the training did.

${REPORT(`{"model": "m....", "file": "...", "verified": true or false}`)}`,
    async check(answer, { mcp }) {
      const list = answerOf(await call(mcp, "train_ask", { dataset: DATASET, request: { op: "models" } }));
      const ids = [...new Set(findAll(list, (x) => typeof x.id === "string" && /^m\d+/.test(x.id)).map((x) => x.id))];
      const models = [];
      for (const id of ids) {
        const m = answerOf(await call(mcp, "train_ask", { dataset: DATASET, request: { op: "model", model: id } }));
        models.push({ id, verified: /"verified"|"passed"|"verification":\{[^}]*"(ok|passed)"/.test(JSON.stringify(m)), answer: m });
      }
      const passed = models.some((m) => m.verified);
      return { passed, models: models.map(({ id, verified }) => ({ id, verified })), detail: models,
        reason: passed ? "an exported model verified by OpenVision's runtime" : "no verified model" };
    },
  },

  11: {
    name: "final inspection workflow",
    calls: 40, seconds: 1800, cost: 0.7, profile: "write", training: true,
    goal: `Assemble the final inspection with the approach you chose and save it as
\`workflows/final.ovflow.json\`. Show on the validation partition that it works. The test partition
is evaluated afterwards, once, by the person running this project, not by you.

${REPORT(`{"workflow": "workflows/final.ovflow.json", "validation_study": "e....", "false_accept_rate": x, "false_reject_rate": x}`)}`,
    async check(answer, { mcp }) {
      const got = lastJson(answer);
      const opened = await call(mcp, "open_workflow", { path: "workflows/final.ovflow.json" });
      if (!opened.ok) return { passed: false, reason: "no workflow at workflows/final.ovflow.json" };
      const diag = await call(mcp, "inspect_workflow", { document: opened.v.document, view: "diagnostics" });
      const errors = findAll(diag.v, (x) => x.severity === "error").length;
      const s = got?.validation_study ? answerOf(await call(mcp, "data_ask", { dataset: DATASET, request: { op: "study", study: got.validation_study } })) : null;
      const onValidation = mentions(s?.definition ?? s, "\"validation\"") && mentions(s, "final.ovflow.json");
      const passed = errors === 0 && onValidation;
      return { passed, errors, validation_study: got?.validation_study ?? null, on_validation: onValidation, reported: got,
        reason: passed ? "a valid final workflow with a validation study" : "see the facts" };
    },
  },
});

export { leakage };
