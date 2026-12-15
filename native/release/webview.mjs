// Drives a packaged release application on Windows through WebView2's remote
// debugging, to run workflows in it with no test build (docs/releasing.md).
// Used by native/onnxruntime/smoke.mjs and native/release/smoke.mjs.
//
// A release build has no way of its own to open the debugging endpoint (only
// a debug build does, apps/desktop/src-tauri/src/lib.rs `context`): the port
// is given to WebView2 from outside, first through the
// WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS variable. When that opens no
// endpoint, what WebView2 received is recorded (the command line of the
// application's msedgewebview2.exe processes and whether DevToolsActivePort
// was written), and, if `policy` allows it, the port is given once more
// through WebView2's documented loader override in the registry
// (HKCU\Software\Policies\Microsoft\Edge\WebView2\AdditionalBrowserArguments,
// value named after the executable), removed again afterwards. The result
// says which way was used and what was seen.

import { spawn, spawnSync } from 'node:child_process';
import { existsSync, readdirSync } from 'node:fs';
import { basename, join } from 'node:path';
import { connect } from '../../apps/desktop/e2e/cdp.mjs';

const policyKey = 'HKCU\\Software\\Policies\\Microsoft\\Edge\\WebView2\\AdditionalBrowserArguments';
const ps = (command) => spawnSync('powershell', ['-NoProfile', '-Command', command], { encoding: 'utf8' }).stdout?.trim() ?? '';
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

function found(dir, name) {
  if (!existsSync(dir)) return false;
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    if (e.isFile() && e.name === name) return true;
    if (e.isDirectory() && found(join(dir, e.name), name)) return true;
  }
  return false;
}

// What WebView2 was started with for this user data folder.
function diagnose(userData, port) {
  const lines = ps(
    `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | Where-Object { $_.CommandLine -like '*${userData.replace(/'/g, "''")}*' } | ForEach-Object { $_.CommandLine }`,
  )
    .split(/\r?\n/)
    .filter(Boolean);
  const browser = lines.find((l) => !/--type=/.test(l));
  return {
    webview_processes: lines.length,
    browser_process_has_port: Boolean(browser && browser.includes(`--remote-debugging-port=${port}`)),
    browser_arguments: browser ? browser.replace(/^"[^"]*"\s*/, '').slice(0, 600) : null,
    devtools_active_port_written: found(userData, 'DevToolsActivePort'),
  };
}

async function attempt({ exe, cwd, env, port, userData, steps, how }) {
  const app = spawn(exe, [], { cwd, env: { ...env, WEBVIEW2_USER_DATA_FOLDER: userData }, stdio: 'ignore' });
  let page = null;
  try {
    page = await connect(port, { timeoutMs: 90_000 });
    await page.waitFor(`typeof window.__TAURI_INTERNALS__?.invoke === 'function'`, 'the application', 60_000);
    return { ok: true, how, result: await steps(page) };
  } catch (e) {
    return { ok: false, how, error: e.message.slice(0, 300), seen: diagnose(userData, port) };
  } finally {
    page?.close();
    spawnSync('taskkill', ['/PID', String(app.pid), '/T', '/F'], { stdio: 'ignore' });
    await sleep(1500);
  }
}

// `steps(page)` runs in the connected application and returns its result.
export async function driveApp({ exe, cwd, env, port, userData, steps, policy = false }) {
  const tried = [];
  let r = await attempt({
    exe,
    cwd,
    env: { ...env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}` },
    port,
    userData: `${userData}-variable`,
    steps,
    how: 'WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS',
  });
  tried.push(r);
  if (!r.ok && policy) {
    const name = basename(exe);
    spawnSync('reg', ['add', policyKey, '/v', name, '/t', 'REG_SZ', '/d', `--remote-debugging-port=${port}`, '/f'], { stdio: 'ignore' });
    try {
      r = await attempt({ exe, cwd, env, port, userData: `${userData}-policy`, steps, how: `registry policy ${policyKey}\\${name}` });
      tried.push(r);
    } finally {
      spawnSync('reg', ['delete', policyKey, '/v', name, '/f'], { stdio: 'ignore' });
    }
  }
  return { ...r, tried };
}

// Opens a workflow in the application, runs it and returns its outputs.
export const runIn = (workflow) => async (page) =>
  JSON.parse(
    await page.evaluate(`(async () => {
      const invoke = window.__TAURI_INTERNALS__.invoke;
      await invoke('open_document', { path: ${JSON.stringify(workflow)} });
      const run = await invoke('run_workflow', { reuse: false });
      return JSON.stringify(run.report.outputs);
    })()`),
  );

export const plain = (v) => v?.value ?? v;
