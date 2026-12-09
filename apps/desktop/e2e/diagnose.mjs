// Diagnoses why the application's web view cannot be reached by the
// end-to-end scenarios on a machine (used in CI on hosted runners).
//
// Starts the built application as the scenarios do, but keeps its output,
// and reports for up to OV_E2E_CONNECT_MS (default 90 s): whether the
// process is alive, whether the WebView2 debugging endpoint answers, which
// WebView2 processes exist and which WebView2 runtime is installed.
// Always exits 0: it reports, it does not judge.

import { spawn, execFileSync } from 'node:child_process';
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../../..');
const APP = process.env.OV_STUDIO ?? join(root, 'target', 'debug', process.platform === 'win32' ? 'openvision-studio.exe' : 'openvision-studio');
const PORT = Number(process.env.OV_E2E_PORT ?? 9399);
const LIMIT = Number(process.env.OV_E2E_CONNECT_MS ?? 90_000);

function run(command, args) {
  try {
    return execFileSync(command, args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }).trim();
  } catch (error) {
    return `(${command} failed: ${error.message.split('\n')[0]})`;
  }
}

console.log(`application: ${APP} (exists: ${existsSync(APP)})`);
if (process.platform === 'win32') {
  for (const key of [
    'HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'HKLM\\SOFTWARE\\Microsoft\\EdgeUpdate\\Clients\\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
  ]) {
    console.log(`WebView2 runtime (${key.split('\\').slice(1, 3).join('\\')}): ${run('reg', ['query', key, '/v', 'pv'])}`);
  }
  console.log(`session: ${run('query', ['session'])}`);
  // Policies can switch remote debugging or browser arguments off.
  for (const key of [
    'HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge',
    'HKLM\\SOFTWARE\\Policies\\Microsoft\\Edge\\WebView2',
    'HKCU\\SOFTWARE\\Policies\\Microsoft\\Edge',
  ]) {
    console.log(`policies ${key}: ${run('reg', ['query', key, '/s']).slice(0, 2000)}`);
  }
}

const work = mkdtempSync(join(tmpdir(), 'ov-e2e-diagnose-'));
const workflow = join(work, 'w.ovflow.json');
writeFileSync(workflow, readFileSync(join(root, 'examples', 'foreground-ratio', 'foreground_ratio.ovflow.json')));
const started = Date.now();
const app = spawn(APP, [workflow], {
  env: {
    ...process.env,
    WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview'),
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${PORT}`, OV_E2E_DEVTOOLS_PORT: String(PORT),
    RUST_BACKTRACE: '1',
  },
  stdio: ['ignore', 'pipe', 'pipe'],
});
let exited = null;
app.on('exit', (code, signal) => {
  exited = { code, signal, after: Date.now() - started };
  console.log(`application exited: code ${code}, signal ${signal}, after ${exited.after} ms`);
});
app.stdout.on('data', (chunk) => process.stdout.write(`[app stdout] ${chunk}`));
app.stderr.on('data', (chunk) => process.stdout.write(`[app stderr] ${chunk}`));

let answered = false;
let lastReport = 0;
while (Date.now() - started < LIMIT && !exited) {
  try {
    const version = await (await fetch(`http://127.0.0.1:${PORT}/json/version`)).json();
    const targets = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
    console.log(`debugging endpoint answered after ${Date.now() - started} ms: ${version.Browser}; ${targets.length} targets: ${targets.map((t) => `${t.type} ${t.url}`).join(', ')}`);
    answered = true;
    break;
  } catch {
    // Not yet.
  }
  if (Date.now() - lastReport > 15_000) {
    lastReport = Date.now();
    if (process.platform === 'win32') {
      console.log(`after ${Date.now() - started} ms, processes:\n${run('tasklist', ['/fi', 'imagename eq msedgewebview2.exe'])}\n${run('tasklist', ['/fi', 'imagename eq openvision-studio.exe'])}`);
    }
  }
  await new Promise((r) => setTimeout(r, 500));
}
if (!answered) console.log(`no debugging endpoint on port ${PORT} within ${LIMIT} ms`);
if (process.platform === 'win32') {
  const powershell = (script) => run('powershell', ['-NoProfile', '-Command', script]);
  console.log(`web view command lines:\n${powershell("Get-CimInstance Win32_Process -Filter \"name='msedgewebview2.exe'\" | ForEach-Object { $_.CommandLine }").slice(0, 4000)}`);
  console.log(`listening ports of the web view and the application:\n${powershell("$ids = (Get-Process msedgewebview2,openvision-studio -ErrorAction SilentlyContinue).Id; Get-NetTCPConnection -State Listen -ErrorAction SilentlyContinue | Where-Object { $ids -contains $_.OwningProcess } | Format-Table -AutoSize LocalAddress,LocalPort,OwningProcess | Out-String")}`);
  console.log(`DevToolsActivePort files:\n${powershell(`Get-ChildItem -Recurse -Filter DevToolsActivePort -Path '${work}', $env:LOCALAPPDATA -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName + ': ' + ((Get-Content $_.FullName) -join ' ') }`)}`);
  console.log(`environment seen by the scenarios: OV_E2E_DEVTOOLS_PORT=${PORT}, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=${PORT}`);
}
app.kill();
process.exit(0);
