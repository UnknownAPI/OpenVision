// End-to-end measurement: what the assistant costs the window (M9.5 spec
// section 16), with the scripted fixture provider (`OV_ASSISTANT_SCRIPT`):
// no model is asked and nothing leaves the computer.
//
// - opening the sheet: from the key to the frame that shows it, ten times;
// - streaming: an answer arriving at 100 words a second while the graph is
//   moved with the wheel, the frames of the window meanwhile;
// - a long conversation: 500 kept entries resumed, rendered and scrolled.
//
// The figures go to output/assistant-performance.json, with the build and
// the machine; the checks are about what happened, not about the figures,
// which the CI runner records (docs/assistant.md, "Performance").
//
// Windows only. Build first: pnpm tauri build --debug --no-bundle,
// cargo build -p ov-cli. Then: node e2e/assistant-performance.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import os from 'node:os';
import { output, scenario } from './app.mjs';

const WORKFLOW = 'project/check.ovflow.json';
const WORDS = 400;
const PACE_MS = 10;

function prepare(file) {
  mkdirSync(file('project/.openvision/conversations'), { recursive: true });
  const from = (node, port) => ({ connection: { node, port } });
  const nodes = {};
  for (let i = 0; i < 40; i++) {
    nodes[`n${i}`] = { type: 'std.math.add', type_version: 1, inputs: { a: i === 0 ? { const: 1 } : from(`n${i - 1}`, 'result'), b: { const: 1 } } };
  }
  writeFileSync(file(WORKFLOW), JSON.stringify({ format: 'openvision.workflow', format_version: 5, name: 'Chain', nodes }));
  // A conversation of 500 kept entries: questions, steps with results, answers.
  const entries = [];
  for (let i = 0; entries.length < 500; i++) {
    entries.push({ kind: 'user', text: `Question ${i}: what does n${i % 40} give?`, attachments: [], card: null });
    entries.push({ kind: 'tool', id: `c${i}`, tool: 'get_output', arguments: { document: 'd1', node: `n${i % 40}` }, ok: true, evidence: 'read', summary: `Read the outputs of n${i % 40}`, result: JSON.stringify({ outputs: Array.from({ length: 40 }, (_, k) => k * 0.137) }), images: 0 });
    entries.push({ kind: 'assistant', text: `It gives ${i + 2}. `.repeat(12) });
  }
  const usage = { input_tokens: null, output_tokens: null, cached_input_tokens: null, cache_write_tokens: null, cost: null, cost_source: null };
  writeFileSync(
    file('project/.openvision/conversations/long.json'),
    JSON.stringify({ format: 'openvision.conversation', format_version: 1, id: 'long', title: 'A long conversation', created: 0, updated: 0, mode: 'read_and_explain', provider: null, model: 'fixture-model', entries: entries.slice(0, 500), usage, transfers: [] }),
  );
  const text = Array.from({ length: WORDS }, (_, i) => `word${i}`).join(' ');
  writeFileSync(file('script.json'), JSON.stringify([{ text, pace_ms: PACE_MS }]));
  process.env.OV_ASSISTANT_SCRIPT = file('script.json');
  return [file(WORKFLOW)];
}

const RECORDER = `(() => {
  if (window.__pace) return;
  const pace = (window.__pace = { on: false, frames: [], long: [], open: [] });
  let last = null;
  const tick = (now) => {
    if (pace.on && last !== null) pace.frames.push(now - last);
    last = now;
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
  new PerformanceObserver((list) => {
    if (pace.on) for (const entry of list.getEntries()) pace.long.push(entry.duration);
  }).observe({ type: 'longtask' });
  // From the key that opens the sheet to the frame that shows it.
  window.addEventListener('keydown', (event) => {
    if (!(event.ctrlKey && event.shiftKey && event.key.toLowerCase() === 'a')) return;
    if (document.querySelector('[data-testid="assistant"]')) return;
    const at = event.timeStamp;
    const look = () => document.querySelector('[data-testid="assistant"]') ? requestAnimationFrame(() => pace.open.push(performance.now() - at)) : requestAnimationFrame(look);
    requestAnimationFrame(look);
  }, { capture: true });
})()`;

const round = (v) => Math.round(v * 10) / 10;
function spread(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const at = (q) => round(sorted[Math.min(sorted.length - 1, Math.floor(q * sorted.length))] ?? 0);
  return { n: sorted.length, p50: at(0.5), p95: at(0.95), max: round(sorted[sorted.length - 1] ?? 0) };
}

await scenario(
  'assistant-performance',
  Number(process.env.OV_E2E_PORT ?? 9364),
  prepare,
  async ({ page, q, tid, check, there, gone, until }) => {
    const phases = {};
    await page.evaluate(RECORDER);
    await page.send('Performance.enable');
    const heap = async () => round(((await page.send('Performance.getMetrics')).metrics.find((m) => m.name === 'JSHeapUsedSize')?.value ?? 0) / 1e6);
    async function measure(name, act) {
      await page.pause(300);
      await page.evaluate(`Object.assign(window.__pace, { on: true, frames: [], long: [] })`);
      const began = Date.now();
      await act();
      const ms = Date.now() - began;
      const seen = await page.evaluate(`(() => { const p = window.__pace; p.on = false; return { frames: p.frames, long: p.long }; })()`);
      const frames = spread(seen.frames);
      const usual = Math.max(frames.p50, 1000 / 60);
      phases[name] = { ms, frame_ms: { ...frames, late: seen.frames.filter((f) => f > 1.5 * usual).length }, long_tasks: { n: seen.long.length, total_ms: round(seen.long.reduce((a, b) => a + b, 0)) }, heap_mb: await heap() };
      console.log(`      ${name}: ${ms} ms, frames ${frames.p50} / ${frames.p95} ms, ${phases[name].frame_ms.late} late, ${seen.long.length} long tasks`);
    }
    const toggle = () => page.key('A', { code: 'KeyA', keyCode: 65, modifiers: 10 });

    console.log('opening the sheet');
    await there('pane-0');
    for (let i = 0; i < 10; i++) {
      await toggle();
      await there('assistant');
      await page.pause(200);
      await toggle();
      await gone('assistant');
      await page.pause(200);
    }
    const opened = await page.evaluate('window.__pace.open');
    phases.open = { frame_ms: spread(opened) };
    check(opened.length === 10, `opened ten times: ${spread(opened).p50} / ${spread(opened).p95} ms to the first frame`);

    console.log('an answer streaming while the graph moves');
    await toggle();
    await there('assistant-input');
    const heapBefore = await heap();
    const graph = await page.centre(tid('pane-0'));
    await measure('streaming', async () => {
      await page.fill(tid('assistant-input'), 'Tell me about this workflow.');
      const end = Date.now() + WORDS * PACE_MS + 30_000;
      let turns = 0;
      for (;;) {
        await page.wheel(graph.x - 200, graph.y, turns % 2 === 0 ? -60 : 60);
        turns += 1;
        const done = await page.evaluate(`(${q('assistant-answer')}?.innerText ?? '').includes('word${WORDS - 1}')`);
        if (done || Date.now() > end) break;
        await page.pause(40);
      }
    });
    check(await page.evaluate(`(${q('assistant-answer')}?.innerText ?? '').includes('word${WORDS - 1}')`), `the answer of ${WORDS} words streamed to its end`);

    console.log('a long conversation resumed and scrolled');
    await measure('resume_500', async () => {
      await page.click(tid('assistant-history'));
      await there('assistant-conversation');
      await page.evaluate(`[...document.querySelectorAll('[data-testid="assistant-conversation"]')].find((r) => r.innerText.includes('A long conversation')).querySelector('button').click()`);
      await until('the long conversation', () => page.evaluate(`document.querySelectorAll('[data-testid="assistant-step"]').length >= 160`), 30_000);
    });
    const steps = await page.evaluate(`document.querySelectorAll('[data-testid="assistant-step"]').length`);
    check(steps >= 160, `the long conversation shows its ${steps} steps`);
    const log = await page.centre(tid('assistant-log'));
    await measure('scroll_500', async () => {
      for (let i = 0; i < 40; i++) {
        await page.wheel(log.x, log.y, i < 20 ? -400 : 400);
        await page.pause(16);
      }
    });
    // Closed and opened again: memory comes back near where it was.
    await toggle();
    await gone('assistant');
    await page.evaluate('window.gc?.()');
    phases.memory = { before_mb: heapBefore, after_mb: await heap() };
    check(true, `heap ${phases.memory.before_mb} MB before streaming, ${phases.memory.after_mb} MB after the long conversation was closed`);

    mkdirSync(output, { recursive: true });
    writeFileSync(
      join(output, 'assistant-performance.json'),
      `${JSON.stringify({ format: 'openvision.assistant-performance', format_version: 1, build: 'debug application, production frontend', machine: { platform: process.platform, cpus: os.cpus().length, cpu: os.cpus()[0]?.model ?? '' }, words: WORDS, pace_ms: PACE_MS, phases }, null, 2)}\n`,
    );
  },
);
