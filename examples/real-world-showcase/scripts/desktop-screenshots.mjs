#!/usr/bin/env node
// Real screenshots of the OpenVision Studio desktop application (debug
// build with OpenCV and ONNX Runtime) driving the showcase workflows,
// taken through the WebView2 DevTools protocol like the repository's e2e
// scenarios. Windows only.
//
//   node desktop-screenshots.mjs <workflow> <dataset> <out-prefix> [sample-index] steps...
//   OV_STUDIO=<app> OV_MEDIA=<folder>: another build, another output folder.
//   steps: image:<id> node:<id> tab:<id> toggle:<port> shot:<name> clip:<name> fit options testids
//          text (viewer lines naming a frame or position) status (status bar) click:<css selector> find:<regex> (matching test ids)
import { spawn } from "node:child_process";
import { mkdirSync, mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { repo, showcase } from "./common.mjs";

const { connect } = await import(pathToFileURL(join(repo, "apps", "desktop", "e2e", "cdp.mjs")).href);
const [workflow, dataset, prefix, sampleIndex = "0", ...steps] = process.argv.slice(2);
const APP = process.env.OV_STUDIO ?? join(repo, "target", "debug", "openvision-studio.exe");
const out = process.env.OV_MEDIA ?? join(showcase, "reports", "media");
mkdirSync(out, { recursive: true });
const work = mkdtempSync(join(tmpdir(), "ov-showcase-"));
const port = 9420 + Math.floor(Math.random() * 50);
const app = spawn(APP, [resolve(workflow), ...(dataset && dataset !== "-" ? [resolve(dataset)] : [])], {
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, "webview"), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, OV_E2E_DEVTOOLS_PORT: String(port) },
  stdio: ["ignore", "ignore", "pipe"],
});
app.stderr.on("data", (d) => process.stderr.write(d));
const tid = (id) => `[data-testid="${id}"]`;
const q = (s) => `document.querySelector(${JSON.stringify(s)})`;
const text = (s) => `(${q(s)}?.innerText ?? '')`;
const page = await connect(port, { timeoutMs: 60000 });
const shot = async (name) => { const f = join(out, `${prefix}-${name}.png`); writeFileSync(f, await page.screenshot()); console.log(f); };
try {
  await page.emulate?.(1600, 1000, 1);
  await page.waitFor(`document.querySelectorAll('.ov-node').length > 0`, "the workflow", 60000);
  await page.pause(1500);
  await shot("graph");
  if (dataset && dataset !== "-") {
    await page.click(tid("tab-dataset"));
    await page.pause(800);
    const rows = await page.evaluate(`[...document.querySelectorAll('[data-testid^="sample-s"]')].length`);
    console.log(`dataset rows: ${rows}`);
    await page.evaluate(`[...document.querySelectorAll('[data-testid^="sample-s"]')][${Number(sampleIndex)}].querySelector('[aria-label^="Show sample"]').click()`);
    await page.waitFor(`${text(tid("status-bar"))}.includes('Last run: completed')`, "the run", 180000);
    await page.pause(2500);
    await shot("dataset-run");
  } else {
    await page.click('[title="Run the workflow (F5)"]');
    await page.waitFor(`${text(tid("status-bar"))}.includes('Last run: completed')`, "the run", 180000);
    await page.pause(2500);
    await shot("run");
  }
  // Optional steps: "image:<node:port>" chooses the primary viewer's image, "node:<id>" selects a node, "tab:<id>", "shot:<name>".
  for (const s of steps) {
    const [kind, ...rest] = s.split(":"); const arg = rest.join(":");
    if (kind === "image") await page.evaluate(`(() => { const sel = document.querySelectorAll('[data-testid="image-viewer"]')[0].querySelector('select[aria-label="Image output"]'); sel.value = ${JSON.stringify(arg)}; sel.dispatchEvent(new Event('change', { bubbles: true })); })()`);
    else if (kind === "node") await page.click(`${tid(`node-${arg}`)} .truncate`);
    else if (kind === "tab") await page.click(tid(`tab-${arg}`));
    else if (kind === "toggle") await page.click(tid(`overlay-toggle-${arg}`));
    else if (kind === "shot") { await page.pause(2000); await shot(arg); continue; }
    else if (kind === "clip") {
      // The viewer region only, at twice the device scale: a legible close-up of the same screen.
      await page.pause(2000);
      const box = JSON.parse(await page.evaluate(`JSON.stringify(document.querySelectorAll('[data-testid="image-viewer"]')[0].getBoundingClientRect())`));
      const r = await page.send("Page.captureScreenshot", { format: "png", clip: { x: box.x, y: box.y, width: box.width, height: box.height, scale: 2 } });
      const f = join(out, `${prefix}-${arg}.png`); writeFileSync(f, Buffer.from(r.data, "base64")); console.log(f); continue;
    }
    else if (kind === "text") { console.log(await page.evaluate(`(() => { const v = document.querySelectorAll('[data-testid="image-viewer"]')[0]; return v ? v.innerText.split(String.fromCharCode(10)).filter(l => l.includes("frame") || l.includes(" at (")).join(" | ") : "no viewer"; })()`)); continue; }
    else if (kind === "status") { console.log(await page.evaluate(`document.querySelector('[data-testid="status-bar"]')?.innerText ?? "no status bar"`)); continue; }
    else if (kind === "find") { console.log(await page.evaluate(`JSON.stringify([...new Set([...document.querySelectorAll('[data-testid]')].map(e => e.dataset.testid).filter(t => new RegExp(${JSON.stringify(arg)}).test(t)))])`)); continue; }
    else if (kind === "controls") { console.log(await page.evaluate(`JSON.stringify([...document.querySelectorAll('button, input[type="checkbox"], [role="switch"]')].map(e => [e.tagName, e.getAttribute('title'), e.getAttribute('aria-label'), (e.closest('label')?.innerText ?? e.innerText ?? '').trim().slice(0, 40), e.dataset.testid ?? null].filter(Boolean).join('|')).filter(s => /label|layer|overlay/i.test(s)))`)); continue; }
    else if (kind === "click") { await page.click(arg); }
    else if (kind === "fit") { await page.click('[title="Fit to the panel (double-click)"]'); }
    else if (kind === "options") { console.log(await page.evaluate(`JSON.stringify([...document.querySelectorAll('[data-testid="image-viewer"]')[0].querySelectorAll('select[aria-label="Image output"] option')].map(o => o.value))`)); continue; }
    else if (kind === "testids") { console.log(await page.evaluate(`JSON.stringify([...new Set([...document.querySelectorAll('[data-testid]')].map(e => e.dataset.testid.replace(/-s\\d+$/, '-s*')))].slice(0, 200))`)); continue; }
    await page.pause(1200);
  }
  console.log("status:", await page.evaluate(text(tid("status-bar"))));
} catch (error) {
  console.error(error);
  writeFileSync(join(out, `${prefix}-failure.png`), await page.screenshot().catch(() => Buffer.alloc(0)));
  process.exitCode = 1;
} finally {
  page.close();
  app.kill();
}
