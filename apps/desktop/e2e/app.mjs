// What a scenario needs around its steps: a folder of its own, the built
// application with its own web view profile, checks that count, and what is
// left to look at when something fails.

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { connect } from './cdp.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const exe = (name) => join(root, 'target', 'debug', process.platform === 'win32' ? `${name}.exe` : name);
const APP = process.env.OV_STUDIO ?? exe('openvision-studio');
const OV = process.env.OV_CLI ?? exe('ov');
export const output = join(here, 'output');

export function ready() {
  if (process.platform !== 'win32') {
    console.log('skipped: this end-to-end test needs WebView2 (Windows)');
    process.exit(0);
  }
  for (const file of [APP, OV]) {
    if (!existsSync(file)) {
      console.error(`missing ${file} — build it first: pnpm tauri build --debug --no-bundle, cargo build -p ov-cli`);
      process.exit(2);
    }
  }
  mkdirSync(output, { recursive: true });
}

/** What `ov` says, which is never what the page shows. */
export function run(...args) {
  const done = spawnSync(OV, [...args, '--json'], { encoding: 'utf8', maxBuffer: 1 << 28 });
  return { status: done.status, answer: JSON.parse(done.stdout || 'null'), said: done.stderr };
}
export function ov(...args) {
  const { status, answer, said } = run(...args);
  if (status !== 0 && status !== 1) throw new Error(`ov ${args.join(' ')}: ${said}\n${JSON.stringify(answer)}`);
  return answer;
}

/**
 * Runs `steps` in the application. `prepare(file)` makes the files and
 * returns the arguments it is started with.
 */
export async function scenario(name, port, prepare, steps) {
  ready();
  const work = mkdtempSync(join(tmpdir(), `ov-e2e-${name}-`));
  const file = (part) => join(work, part);
  const answers = file('answers.json');
  const answer = (...values) => writeFileSync(answers, JSON.stringify(values));
  answer();
  let passed = 0;
  let page = null;
  let app = null;
  let said = '';
  let failed = false;
  /**
   * The processes of the web view's browser that use this scenario's
   * profile. WebView2 lets them end after the application; a window started
   * while they live is served by them, with the old page still listed.
   */
  const browsers = () => {
    // The unique name of the scenario's folder: a short (8.3) form of the path before it is not compared.
    const folder = `${basename(work)}\\webview`.toLowerCase();
    const listed = spawnSync('powershell', ['-NoProfile', '-Command', "Get-CimInstance Win32_Process -Filter \"Name='msedgewebview2.exe'\" | ForEach-Object { \"$($_.ProcessId) $($_.CommandLine)\" }"], { encoding: 'utf8' });
    return (listed.stdout ?? '').split(/\r?\n/).filter((line) => line.toLowerCase().includes(folder)).map((line) => line.split(' ')[0]);
  };
  /** Page ids of windows that ended. */
  const endedPages = [];
  async function start(args) {
    if (app !== null) {
      // Ready for a new window: the old one's browser processes have ended.
      const since = Date.now();
      let left = browsers();
      while (left.length > 0 && Date.now() - since < 60_000) {
        await new Promise((done) => setTimeout(done, 100));
        left = browsers();
      }
      const waited = Date.now() - since;
      if (left.length > 0) throw new Error(`the web view of the window that ended still runs after ${waited} ms (processes ${left.join(', ')})`);
      if (waited > 500) console.log(`      (the web view of the window that ended ran on for ${waited} ms)`);
    }
    app = spawn(APP, args, {
      env: {
        ...process.env,
        WEBVIEW2_USER_DATA_FOLDER: file('webview'),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
        OV_E2E_DEVTOOLS_PORT: String(port),
        OV_E2E_DIALOG_ANSWERS: answers,
        OV_AUTHOR: 'Ada',
      },
      stdio: ['ignore', 'ignore', 'pipe'],
    });
    app.stderr.on('data', (chunk) => (said = (said + chunk).slice(-4000)));
    const again = endedPages.length > 0;
    const connected = await connect(port, { not: endedPages });
    if (again) {
      // One window, the new one: nothing of the old is left to be reached.
      const pages = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).filter((t) => t.type === 'page');
      if (pages.length !== 1 || pages[0].id !== connected.target) throw new Error(`opened again: ${pages.length} pages answer (${pages.map((t) => t.url).join(', ')})`);
    }
    // The steps hold on to the page they were given.
    page = page ? Object.assign(page, connected) : connected;
  }
  /** Closes the window as its own cross does, and waits until it is gone. */
  async function leave() {
    const ended = app.exitCode !== null || app.signalCode !== null;
    const gone = ended ? Promise.resolve() : new Promise((done) => app.once('exit', done));
    // A window that closed itself has no page left to ask anything.
    if (!ended) await page.pause(1000); // what is kept is written a moment after it changed
    endedPages.push(page.target);
    page.close();
    spawnSync('taskkill', ['/PID', String(app.pid)]);
    const late = setTimeout(() => app.kill(), 15_000);
    await gone;
    clearTimeout(late);
  }
  try {
    await start(await prepare(file));

    const tid = (id) => `[data-testid="${id}"]`;
    const q = (id) => `document.querySelector(${JSON.stringify(tid(id))})`;
    const text = (id) => page.evaluate(`(${q(id)}?.innerText ?? '').replace(/\\s+/g, ' ').trim()`);
    const usable = (id) => page.waitFor(`${q(id)} !== null && !${q(id)}.disabled`, `${id} to be usable`, 30_000);
    const click = async (id) => {
      await usable(id);
      await page.click(tid(id));
    };
    await steps({
      page,
      /** The window closed and opened again, with another command line. */
      again: async (args) => {
        await leave();
        await start(args);
      },
      /** Asks the window to close, as its own cross does, and does not wait. */
      knock: () => void spawnSync('taskkill', ['/PID', String(app.pid)]),
      /** Waits until the application has ended by itself. */
      closed: (waitMs = 20_000) =>
        new Promise((done, fail) => {
          if (app.exitCode !== null || app.signalCode !== null) return done();
          const late = setTimeout(() => fail(new Error('the window did not close')), waitMs);
          app.once('exit', () => (clearTimeout(late), done()));
        }),
      file,
      answer,
      tid,
      q,
      text,
      click,
      check(condition, description) {
        if (!condition) throw new Error(`FAILED: ${description}`);
        passed += 1;
        console.log(`  ok  ${description}`);
      },
      shot: async (as) => writeFileSync(join(output, `${as}.png`), await page.screenshot()),
      there: (id, waitMs = 20_000) => page.waitFor(`${q(id)} !== null`, id, waitMs),
      gone: (id, waitMs = 20_000) => page.waitFor(`${q(id)} === null`, `${id} to go`, waitMs),
      has: (id, wanted, waitMs = 30_000) => page.waitFor(`(${q(id)}?.innerText ?? '').replace(/\\s+/g, ' ').includes(${JSON.stringify(wanted)})`, `${id}: ${wanted}`, waitMs),
      choose: async (id, value) => {
        await page.waitFor(`[...(${q(id)}?.options ?? [])].some((o) => o.value === ${JSON.stringify(value)})`, `${id} to offer ${value}`, 20_000);
        await page.evaluate(`(() => { const s = ${q(id)}; s.value = ${JSON.stringify(value)}; s.dispatchEvent(new Event('change', { bubbles: true })); })()`);
      },
      /** Types into a field as a person does, and leaves it. */
      put: async (id, value) => {
        await click(id);
        await page.evaluate(`${q(id)}.select()`);
        await page.send('Input.insertText', { text: String(value) });
        await page.evaluate(`${q(id)}.dispatchEvent(new Event('change', { bubbles: true }))`);
      },
      until: async (what, test, waitMs = 60_000) => {
        const end = Date.now() + waitMs;
        for (;;) {
          const value = await test();
          if (value) return value;
          if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
          await page.pause(100);
        }
      },
    });
    console.log(`\n${passed} checks passed`);
  } catch (error) {
    failed = true;
    console.error(`\n${error.stack ?? error}\n(${passed} checks passed before the failure)`);
    try {
      writeFileSync(join(output, `${name}-failed.png`), await page.screenshot());
      console.error(await page.evaluate(`document.body.innerText.slice(0, 3000)`));
    } catch {
      // The application is gone; what it printed follows.
    }
    if (said) console.error(`the application said:\n${said}`);
  } finally {
    page?.close();
    app?.kill();
    await new Promise((done) => setTimeout(done, 300));
    try {
      rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
    } catch {
      // The web view may still hold its folder.
    }
  }
  process.exit(failed ? 1 : 0);
}
