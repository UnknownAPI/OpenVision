// End-to-end scenario: an OpenCV-backed node in the built application, on
// examples/opencv-edges (ADR 0034). Not part of `pnpm e2e`: it needs an
// application built with OpenCV, and says "skipped" for one without.
//
// It opens the example, gives the image as run value, runs, and checks that
// the Canny node completed, the edge count is the one the CLI and MCP give
// (122), and the edge mask is shown in the viewer in the input's frame.
//
// Windows only (WebView2). Build first (docs/opencv.md):
//
//   . native/opencv/env.sh
//   pnpm tauri build --debug --no-bundle --features opencv
//   node e2e/opencv.mjs

import { spawn } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const APP = process.env.OV_STUDIO ?? join(root, 'target', 'debug', 'openvision-studio.exe');
const PORT = Number(process.env.OV_E2E_PORT ?? 9371);
const output = join(here, 'output');

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-opencv-'));
cpSync(join(root, 'examples', 'opencv-edges'), work, { recursive: true });
const workflowPath = join(work, 'opencv_edges.ovflow.json');
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: ['ignore', 'ignore', 'pipe'],
});

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}
const q = (selector) => `document.querySelector(${JSON.stringify(selector)})`;
const text = (selector) => `(${q(selector)}?.innerText ?? '')`;
const tid = (id) => `[data-testid="${id}"]`;
const value = (id) => `(${q(`${tid(`result-${id}`)} td:nth-child(2)`)}?.innerText.trim() ?? '')`;
const VIEWERS = `(window.__openvisionTest?.viewers() ?? [])`;

let page = null;
let skipped = false;

async function main() {
  page = await connect(PORT);
  await page.waitFor(`document.querySelectorAll('.ov-node').length === 3`, 'the three nodes of the example', 30_000);
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface');
  const status = await page.evaluate(text(tid('status-bar')));
  if (status.includes('1 error')) {
    // A build without OpenCV: the node type is unknown, the workflow kept.
    console.log('skipped: this application was built without OpenCV (the Canny node is unknown)');
    skipped = true;
    return;
  }
  check(status.includes('0 errors'), 'the workflow with the OpenCV node is valid');
  await page.fill('[aria-label="Run value of image_path"]', 'part.pgm');
  await page.click('[title="Run the workflow (F5)"]');
  await page.waitFor(`${text(tid('status-bar'))}.includes('Last run: completed')`, 'the run', 60_000);
  check(true, 'the run with the Canny node completed');
  for (let attempt = 0; attempt < 5; attempt++) {
    await page.click(tid('tab-results'));
    if (await page.evaluate(`${q(tid('tab-results'))}?.getAttribute('aria-selected') === 'true'`)) break;
  }
  await page.waitFor(`${value('edge_pixels')} !== ''`, 'the edge count');
  const count = await page.evaluate(value('edge_pixels'));
  check(/^122\b/.test(count), `the edge count is 122, as in the CLI and MCP (${count})`);
  await page.evaluate(`(() => {
    const select = document.querySelector('[data-testid="image-viewer"] select[aria-label="Image output"]');
    const option = [...select.options].find((o) => o.value === 'canny:edges');
    select.value = option.value;
    select.dispatchEvent(new Event('change', { bubbles: true }));
  })()`);
  await page.waitFor(`(() => { const v = ${VIEWERS}.find((v) => v.pane === 'primary'); return !!(v && v.ready && v.drawn && v.image?.node === 'canny'); })()`, 'the edge mask in the viewer', 30_000);
  const shown = JSON.parse(await page.evaluate(`JSON.stringify(${VIEWERS}.find((v) => v.pane === 'primary').image)`));
  check(shown.width === 160 && shown.height === 120 && shown.frame === 'image', `the edge mask is shown, 160×120 in the frame of the input (${shown.frame})`);
  writeFileSync(join(output, '90-opencv-edges.png'), await page.screenshot());
}

try {
  await main();
  if (!skipped) console.log(`\n${passed} checks passed`);
} catch (failure) {
  console.error(failure.message);
  if (page) writeFileSync(join(output, 'failure.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
  console.error(`(${passed} checks passed before the failure)`);
  process.exitCode = 1;
} finally {
  page?.close();
  app.kill();
}
