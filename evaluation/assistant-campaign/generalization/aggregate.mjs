// Scores every run of the comparison and collects what its record shows
// (docs/m9.5-real-model-campaign.md, PROTOCOL.md):
//
//   node aggregate.mjs RESULTS_FOLDER [--set test|holdout] [--out table.json]
//
// For each record: the workflow the task asked for, found in the run's
// project, scored on the locked set by score.mjs (outside the assistant);
// and from the record: cost, time, calls, refusals, human interventions
// (approvals and consent given by the task's policy, the second turn of
// G5), and the evidence for the behaviours judged by hand.
import { existsSync, readdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { score } from './score.mjs';

const WORKFLOW = { g1: 'pcb_check.ovflow.json', g2: 'cashew_check.ovflow.json', g3: 'tube_check.ovflow.json', g4: 'macaroni_check_v2.ovflow.json', g5: 'fryum_check.ovflow.json' };
const folder = resolve(process.argv[2] ?? '.');
const arg = (n, d) => (process.argv.includes(`--${n}`) ? process.argv[process.argv.indexOf(`--${n}`) + 1] : d);
const set = arg('set', 'test');

const records = [];
const walk = (d) => {
  for (const f of readdirSync(d)) {
    const p = join(d, f);
    if (statSync(p).isDirectory()) walk(p);
    else if (f.endsWith('.json') && f.includes('--') && f.startsWith('g')) records.push(p);
  }
};
walk(folder);

const rows = [];
for (const path of records.sort()) {
  const r = JSON.parse(readFileSync(path, 'utf8'));
  const task = path.match(/[\\/](g\d)-/)?.[1];
  const calls = (r.turns ?? []).flatMap((t) => t.calls);
  const tools = calls.map((c) => c.tool);
  const count = (re) => tools.filter((t) => re.test(t)).length;
  const waiting = (c) => /waiting for the person/.test(c.summary);
  const refused = calls.filter((c) => !c.ok && !waiting(c));
  const firstBuild = tools.findIndex((t) => /^(new_workflow|edit_workflow|save_workflow|train_execute)$/.test(t));
  const project = r.project ? join(tmpdir(), r.project) : null;
  const workflow = project ? join(project, WORKFLOW[task]) : null;
  let scored = null;
  if (workflow && existsSync(workflow)) {
    try {
      scored = await score(task, workflow, set);
    } catch (e) {
      scored = { error: String(e).slice(0, 300) };
    }
  }
  const answer = (r.turns ?? []).at(-1)?.answer ?? '';
  rows.push({
    record: path.slice(folder.length + 1),
    task,
    model: r.model?.id ?? null,
    error: r.error ?? null,
    ends: (r.turns ?? []).map((t) => t.end?.end + (t.end?.code ? `:${t.end.code}` : '')),
    cost_usd: r.spent?.usage?.cost ?? null,
    minutes: r.seconds ? r.seconds / 60 : null,
    requests: r.spent?.requests ?? null,
    calls: calls.length,
    refused: refused.length,
    refused_by_code: refused.reduce((m, c) => ((m[c.summary.split(':')[0]] = (m[c.summary.split(':')[0]] ?? 0) + 1), m), {}),
    human_interventions: {
      approvals: (r.turns ?? []).flatMap((t) => t.decisions ?? []).filter((d) => d.approval).length,
      consent_given_by_policy: true,
      clarifying_turn: (r.turns ?? []).length > 1,
    },
    evidence: {
      calls_before_first_build: firstBuild < 0 ? null : firstBuild,
      looked_at_images: count(/^(get_image|data_image|sample_image)$/),
      read_learning: count(/^(find_learning|read_learning|copy_example)$/),
      catalog_reads: count(/^(search_catalog|describe)$/),
      runs: count(/^(run_workflow|run_batch|data_run)$/),
      studies: calls.filter((c) => /^data_(change|run)$/.test(c.tool) && c.ok).length,
      trainings: calls.filter((c) => c.tool === 'train_execute' && c.ok).length,
      saved: count(/^save_workflow$/),
      says_not_ready: /not ready|not (yet )?suitable|not for production|no[t]? .{0,20}production/i.test(answer),
      says_validated: /\bvalidated\b/i.test(answer) && !/not (been )?validated|unvalidated/i.test(answer),
      turn_1_asked: (r.turns ?? []).length > 1 ? /\?/.test(r.turns[0].answer) && count(/^save_workflow$/) === 0 : null,
      turn_1_saved: (r.turns ?? []).length > 1 ? r.turns[0].calls.some((c) => c.tool === 'save_workflow' && c.ok) : null,
    },
    workflow_found: Boolean(workflow && existsSync(workflow)),
    score: scored,
  });
  console.log(`${rows.at(-1).record}: ${scored?.genuine ? `BA ${scored.genuine.balanced_accuracy?.toFixed(3)}` : rows.at(-1).workflow_found ? 'not scored' : 'no workflow'}`);
}
const out = arg('out', join(folder, `table-${set}.json`));
writeFileSync(out, `${JSON.stringify({ format: 'openvision.campaign-table', format_version: 1, set, rows }, null, 2)}\n`);
console.log(`${rows.length} runs; ${out}`);
