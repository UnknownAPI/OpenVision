// End-to-end scenario: a 6000 × 4000 image in the built application.
//
// The viewer must show a large image without transferring it whole: an
// overview first, then tiles of the visible area at the level of detail the
// zoom needs (ADR 0027). This scenario runs a workflow that loads a
// generated 6000 × 4000 grey image whose pixel at (x, y) is
// (7x + 13y) mod 251, then, with real mouse and keyboard input:
//
// - checks that the first frame comes from an overview of at most 1024
//   pixels and that no request asks for the whole image;
// - shows 100 % with the `1` key and checks that full-resolution tiles are
//   fetched for the visible area only and drawn exactly (canvas pixels equal
//   source values);
// - reads the pixel under the pointer and compares it with the formula;
// - pans with the arrow keys and fits with `0`.
//
// It prints the times it observed (including its 50 ms polling interval and
// the debug build's speed: indications, not benchmarks) and the bytes of
// every image request.
//
// Windows only (WebView2 remote debugging). Build first:
//
//   pnpm tauri build --debug --no-bundle
//   node e2e/large-image.mjs

import { spawn } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';
import { viewerTools } from './viewer.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9356);
const output = join(here, 'output');
const WIDTH = 6000;
const HEIGHT = 4000;
const value = (x, y) => (7 * x + 13 * y) % 251;

if (process.platform !== 'win32') {
  console.log('skipped: this end-to-end test needs WebView2 (Windows)');
  process.exit(0);
}
if (!existsSync(APP)) {
  console.error(`missing ${APP} — build it first (see the header of this file)`);
  process.exit(2);
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-large-'));
const workflowPath = join(work, 'large_image.ovflow.json');
const header = Buffer.from(`P5\n${WIDTH} ${HEIGHT}\n255\n`, 'ascii');
const pixels = Buffer.alloc(WIDTH * HEIGHT);
for (let y = 0; y < HEIGHT; y++) for (let x = 0; x < WIDTH; x++) pixels[y * WIDTH + x] = value(x, y);
writeFileSync(join(work, 'large.pgm'), Buffer.concat([header, pixels]));
writeFileSync(
  workflowPath,
  JSON.stringify(
    {
      format: 'openvision.workflow',
      format_version: 3,
      name: 'Large image',
      description: 'Loads a generated 6000 × 4000 grey image, for e2e/large-image.mjs.',
      inputs: {},
      outputs: {},
      variables: {},
      nodes: { load: { type: 'std.image.load', type_version: 1, inputs: { path: { const: 'large.pgm' } } } },
    },
    null,
    2,
  ),
);
mkdirSync(output, { recursive: true });

const app = spawn(APP, [workflowPath], {
  env: { ...process.env, WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'), OV_E2E_DEVTOOLS_PORT: String(PORT) },
  stdio: 'ignore',
});

let passed = 0;
function check(condition, description) {
  if (!condition) throw new Error(`FAILED: ${description}`);
  passed += 1;
  console.log(`  ok  ${description}`);
}
const measured = (what, ms) => console.log(`      ${what}: ${ms} ms`);

/** The image requests made so far: URL query and body size where the web view reports it. */
const requests = `performance.getEntriesByType('resource')
  .filter((e) => e.name.includes('ovimage'))
  .map((e) => ({ query: Object.fromEntries(new URL(e.name).searchParams), bytes: e.decodedBodySize || e.encodedBodySize || 0 }))`;

let page = null;

async function main() {
  page = await connect(PORT);
  const viewer = viewerTools(page);
  const shot = async (name) => writeFileSync(join(output, `${name}.png`), await page.screenshot());
  const key = (name, code, keyCode, text) => page.key(name, { code, keyCode, text });

  console.log('a 6000 × 4000 image: first frame from an overview');
  await page.waitFor(`document.querySelectorAll('.ov-node').length === 1`, 'the node of the workflow');
  await page.waitFor(`window.__openvisionTest?.version === 1`, 'the read-only test interface of the debug build');
  const started = Date.now();
  await page.click('[title="Run the workflow (F5)"]');
  let v = await viewer.settled('the first frame of the large image', `v.image?.width === ${WIDTH}`, 60_000);
  measured('run click to first frame (load of a 24 MB PGM in a debug build included)', Date.now() - started);
  check(v.raster.width === WIDTH && v.raster.height === HEIGHT, 'the viewer works in the 6000 × 4000 source pixels');
  check(v.overview && Math.max(v.overview.width, v.overview.height) <= 1024, `the first frame is an overview of ${v.overview?.width}×${v.overview?.height}`);
  check(v.tiles.level === null && v.tiles.cached === 0, 'fitted, the overview is enough: no tiles are fetched');
  await shot('50-large-fitted');

  console.log('100 %: full-resolution tiles of the visible area only');
  const area = v.area;
  const middle = { x: area.left + area.width / 2, y: area.top + area.height / 2 };
  // Focus the viewer with a click (no movement, so nothing pans).
  await page.mouse('mousePressed', middle.x, middle.y);
  await page.mouse('mouseReleased', middle.x, middle.y);
  const zoomed = Date.now();
  await key('1', 'Digit1', 49, '1');
  v = await viewer.settled('full-resolution tiles at 100 %', 'v.view.scale === 1 / v.devicePixelRatio && v.tiles.level === 0 && v.tiles.cached > 0', 60_000);
  measured('`1` to the visible tiles drawn', Date.now() - zoomed);
  const ratio = v.devicePixelRatio;
  check(Math.abs(v.view.scale * ratio - 1) < 1e-9, 'the `1` key shows one source pixel per device pixel');
  check((await page.evaluate(`document.querySelector('[data-testid="image-zoom"]')?.innerText ?? ''`)).includes('100%'), 'the zoom label reads 100%');
  const visible = (v.area.width / v.view.scale) * (v.area.height / v.view.scale);
  const tileCount = Math.ceil((v.area.width / v.view.scale) / 512 + 1) * Math.ceil((v.area.height / v.view.scale) / 512 + 1);
  check(v.tiles.cached <= tileCount, `${v.tiles.cached} tiles cover the ${Math.round(visible / 1e3)}k visible source pixels (at most ${tileCount})`);
  check(v.tiles.errors === 0, 'no tile request failed');
  let all = await page.evaluate(requests);
  const regions = all.filter((r) => 'x' in r.query);
  check(regions.length > 0 && regions.every((r) => Number(r.query.w) * Number(r.query.h) <= 512 * 512 && Number(r.query.level ?? 0) === 0), 'the tiles are level-0 regions of at most 512 × 512 pixels');
  check(all.every((r) => 'x' in r.query || Number(r.query.max) <= 1024), 'no request asks for the image at more than 1024 pixels');
  // The canvas shows source values exactly: unsmoothed, one source pixel per
  // device pixel. Probe the centre of a source pixel near the middle.
  const probe = viewer.toImage(v, middle.x, middle.y);
  const sx = Math.floor(probe.x);
  const sy = Math.floor(probe.y);
  const at = viewer.toScreen(v, sx + 0.5, sy + 0.5);
  const drawnValue = await viewer.canvasPixel(at.x, at.y);
  check(
    drawnValue[0] === value(sx, sy) && drawnValue[1] === value(sx, sy) && drawnValue[3] === 255,
    `the canvas shows source pixel (${sx}, ${sy}) exactly: ${drawnValue[0]}, expected ${value(sx, sy)}`,
  );
  await shot('51-large-100');

  console.log('the pixel under the pointer, at full resolution');
  await page.mouse('mouseMoved', at.x, at.y, { buttons: 0 });
  v = await viewer.settled('the pixel readout', `v.sample && v.sample.values !== null`);
  check(v.sample.x === sx && v.sample.y === sy, `the readout names the pixel under the pointer (${v.sample.x}, ${v.sample.y})`);
  check(v.sample.channels === 1 && v.sample.values[0] === value(sx, sy), `its value is the source value ${value(sx, sy)}`);
  const readout = await page.evaluate(`document.querySelector('[data-testid="pixel-values"]')?.innerText ?? ''`);
  check(readout.replace(/\s+/g, ' ').includes(`I ${value(sx, sy)}`), `the status line shows "${readout.trim()}"`);

  console.log('histogram and profile from the source pixels');
  await page.click('[aria-label="Histogram"]');
  v = await viewer.settled('the histogram of the visible part', 'v.analysis.histogram !== null', 30_000);
  const counted = v.analysis.histogram;
  // The same statistics from the formula, over the rectangle the backend counted.
  let total = 0;
  let low = 255;
  let high = 0;
  for (let y = counted.region.y; y < counted.region.y + counted.region.height; y++) {
    for (let x = counted.region.x; x < counted.region.x + counted.region.width; x++) {
      const p = value(x, y);
      total += p;
      low = Math.min(low, p);
      high = Math.max(high, p);
    }
  }
  const pixelsCounted = counted.region.width * counted.region.height;
  check(
    counted.pixels === pixelsCounted && Math.abs(counted.region.width - v.area.width / v.view.scale) <= 2,
    `the histogram counts the ${counted.region.width}×${counted.region.height} visible source pixels`,
  );
  const intensity = counted.channels[0];
  check(
    intensity.name === 'I' && intensity.min === low && intensity.max === high && Math.abs(intensity.mean - total / pixelsCounted) < 1e-9,
    `its minimum, maximum and mean are those of the source (${intensity.min}, ${intensity.max}, ${intensity.mean.toFixed(3)})`,
  );
  check((await page.evaluate(`document.querySelector('[data-testid="histogram-I"]')?.innerText ?? ''`)).includes(`min ${low} max ${high}`), 'the histogram is shown with its statistics');
  await page.click('[aria-label="Profile tool"]');
  // Along a row through pixel centres, 120 pixels long, drawn with the mouse.
  const start = viewer.toScreen(v, sx - 60 + 0.5, sy + 0.5);
  const end = viewer.toScreen(v, sx + 60 + 0.5, sy + 0.5);
  await page.drag({ x: Math.round(start.x), y: Math.round(start.y) }, { x: Math.round(end.x), y: Math.round(end.y) }, 10);
  v = await viewer.settled('the profile along the drawn line', 'v.analysis.profile !== null', 30_000);
  const [x0, y0] = v.analysis.line.from;
  const [x1, y1] = v.analysis.line.to;
  const length = Math.hypot(x1 - x0, y1 - y0);
  check(Math.abs(v.analysis.profile.length - length) < 1e-9 && Math.abs(length - 120) <= 2, `the profile is as long as the drawn line (${length.toFixed(2)} px)`);
  const expected = [];
  for (let d = 0; d <= Math.floor(length); d++) {
    const t = length > 0 ? d / length : 0;
    expected.push(value(Math.floor(x0 + (x1 - x0) * t), Math.floor(y0 + (y1 - y0) * t)));
  }
  if (length > Math.floor(length)) expected.push(value(Math.floor(x1), Math.floor(y1)));
  check(
    JSON.stringify(v.analysis.profile.values) === JSON.stringify(expected),
    `its ${expected.length} values are the source values along the line`,
  );
  check((await page.evaluate(`document.querySelector('[data-testid="profile-caption"]')?.innerText ?? ''`)).includes(`${expected.length} samples`), 'the profile is shown with its length');
  // The same line as a measurement: its direction, as people read the image (y down).
  const angle = (Math.atan2(-(y1 - y0), x1 - x0) * 180) / Math.PI;
  const shownAngle = Number((await page.evaluate(`document.querySelector('[data-testid="profile-angle"]')?.innerText ?? ''`)).replace('°', ''));
  check(Math.abs(shownAngle - angle) < 0.05, `the measured angle of the drawn line is shown (${shownAngle}°)`);
  await shot('52-large-analysis');
  await page.click('[aria-label="Profile tool"]');
  await page.click('[aria-label="Histogram"]');

  console.log('keyboard: pan and fit');
  // The toolbar buttons had the focus: give it back to the viewer with a click.
  v = await viewer.settled('the viewer after the analysis');
  const inside = { x: v.area.left + v.area.width / 2, y: v.area.top + v.area.height / 2 };
  await page.mouse('mousePressed', inside.x, inside.y);
  await page.mouse('mouseReleased', inside.x, inside.y);
  v = await viewer.settled('the viewer focused');
  const before = v.view;
  for (let i = 0; i < 5; i++) await key('ArrowRight', 'ArrowRight', 39);
  v = await viewer.settled('the panned view', `v.view.x !== ${before.x}`, 60_000);
  check(Math.abs(v.view.x - (before.x - 200)) < 1e-9 && v.view.y === before.y, 'five right arrows pan the view by 200 CSS pixels');
  check(v.tiles.errors === 0 && v.tiles.cached > 0, `panning fetches the newly visible tiles (${v.tiles.cached} cached, ${(v.tiles.bytes / 2 ** 20).toFixed(1)} MiB of ${(v.tiles.budget / 2 ** 20).toFixed(0)} MiB)`);
  await key('0', 'Digit0', 48, '0');
  v = await viewer.settled('the fitted view', `v.tiles.level === null && v.view.scale < 0.5`);
  check(v.view.x >= 0 && v.view.y >= 0 && v.view.scale * WIDTH <= v.area.width + 1, 'the `0` key fits the whole image');

  all = await page.evaluate(requests);
  const transferred = all.reduce((sum, r) => sum + r.bytes, 0);
  console.log(`      image requests: ${all.length}; bytes reported by the web view: ${transferred > 0 ? `${(transferred / 2 ** 20).toFixed(2)} MiB` : 'not reported for this scheme'}`);
  check(all.length <= 1 + 64, `the whole session made ${all.length} image requests, not one per pixel row or repaint`);
  page.close();
}

let failure = null;
try {
  await main();
} catch (error) {
  failure = error;
  if (page) writeFileSync(join(output, 'large-failure.png'), await page.screenshot().catch(() => Buffer.alloc(0)));
}
app.kill();
await new Promise((resolve) => setTimeout(resolve, 300));
try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // The profile can stay locked for a moment after the application exits.
}
if (failure) {
  console.error(`\n${failure.message}\n(${passed} checks passed before the failure)`);
  process.exit(1);
}
console.log(`\n${passed} checks passed`);
