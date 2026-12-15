#!/usr/bin/env node
// Smoke test of a portable package (package.mjs) outside the developer
// environment: the folder is copied to a temporary directory, and its
// programs run with an environment that has no OV_ONNXRUNTIME or
// ORT_DYLIB_PATH, no Rust, Node or repository on PATH, from a working
// directory outside the repository.
//
//   node native/onnxruntime/smoke.mjs [<package folder>]
//
// Checks: `ov backends` finds ONNX Runtime beside the executable; `ov test`
// passes the classification and inference examples; a library that no
// longer matches its recorded digest is refused; and the packaged release
// application (driven through WebView2's remote debugging, no test build)
// opens and runs the classification example on ONNX Runtime with the
// hand-computed result.
//
// The application is driven by native/release/webview.mjs: the port reaches
// WebView2 through WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS and, with
// OV_SMOKE_WEBVIEW2_POLICY=1 (release.yml), through WebView2's registry
// loader override when the variable opens no endpoint; what WebView2 was
// started with is printed for every attempt.

import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { driveApp, plain, runIn } from '../release/webview.mjs';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const windows = process.platform === 'win32';
const exe = windows ? '.exe' : '';
const platform = `${{ win32: 'windows', linux: 'linux' }[process.platform]}-${process.arch === 'x64' ? 'x64' : process.platform === 'linux' ? 'aarch64' : 'arm64'}`;
const source = resolve(process.argv[2] ?? join(root, 'target', 'package', `openvision-${platform}-onnx`));
if (!existsSync(join(source, 'openvision-package.json'))) {
  console.error(`${source} is not a package: run native/onnxruntime/package.mjs first`);
  process.exit(2);
}

let passed = 0;
let failed = 0;
function check(ok, what, detail = '') {
  if (ok) passed++;
  else failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? ` (${detail})` : ''}`);
}

const work = mkdtempSync(join(tmpdir(), 'ov-package-smoke-'));
const pkg = join(work, 'OpenVision');
cpSync(source, pkg, { recursive: true });
const examples = join(work, 'examples');
cpSync(join(root, 'examples', 'onnx-inference'), join(examples, 'onnx-inference'), { recursive: true });

// A clean environment: what Windows (or a login shell) gives a user, nothing more.
const keep = windows ? ['SystemRoot', 'windir', 'SystemDrive', 'TEMP', 'TMP', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'ProgramData', 'ProgramFiles', 'ProgramFiles(x86)', 'COMPUTERNAME', 'USERNAME', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE'] : ['HOME', 'USER', 'TMPDIR', 'DISPLAY', 'XDG_RUNTIME_DIR'];
const env = Object.fromEntries(keep.filter((k) => process.env[k] !== undefined).map((k) => [k, process.env[k]]));
env.PATH = windows ? `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}` : '/usr/bin:/bin';
check(!('OV_ONNXRUNTIME' in env) && !('ORT_DYLIB_PATH' in env), 'the environment names no ONNX Runtime');

const ov = (dir, args) => spawnSync(join(dir, `ov${exe}`), args, { cwd: work, env, encoding: 'utf8', maxBuffer: 1 << 26 });

// 1. The CLI finds the packaged runtime.
let r = ov(pkg, ['backends', '--json']);
const backends = JSON.parse(r.stdout).backends;
const onnx = backends.find((b) => b.id === 'openvision.onnx');
check(onnx?.availability?.state === 'available', 'ov backends: ONNX Runtime is available', `${onnx?.availability?.state}: ${onnx?.availability?.detail}`);
check(String(onnx?.availability?.detail ?? '').includes(join(pkg, windows ? 'onnxruntime.dll' : 'libonnxruntime.so')), 'loaded from the package folder, found beside the executable');

// 2. Inference from the packaged CLI.
for (const suite of ['onnx_inference', 'classify_brightness', 'detect_parts']) {
  r = ov(pkg, ['test', join(examples, 'onnx-inference', `${suite}.ovtest.json`)]);
  check(r.status === 0, `ov test ${suite}`, (r.stderr || r.stdout).trim().split('\n').pop());
}

// 3. A changed library is refused.
const tampered = join(work, 'tampered');
cpSync(pkg, tampered, { recursive: true });
const library = join(tampered, windows ? 'onnxruntime.dll' : 'libonnxruntime.so');
const bytes = readFileSync(library);
bytes[bytes.length - 1] ^= 0xff;
writeFileSync(library, bytes);
r = ov(tampered, ['backends', '--json']);
const refused = JSON.parse(r.stdout).backends.find((b) => b.id === 'openvision.onnx');
const why = JSON.stringify(refused?.availability ?? r.stdout.slice(0, 300));
check(refused?.availability?.state !== 'available' && why.includes('does not match'), 'a library changed after packaging is refused', why.slice(0, 220));

// 4. The packaged release application runs inference.
if (windows) {
  const workflow = join(examples, 'onnx-inference', 'classify_brightness.ovflow.json');
  const r = await driveApp({
    exe: join(pkg, 'openvision-studio.exe'),
    cwd: work,
    env,
    port: 9391,
    userData: join(work, 'webview'),
    policy: process.env.OV_SMOKE_WEBVIEW2_POLICY === '1',
    steps: runIn(workflow),
  });
  for (const t of r.tried) console.log(`     ${t.how}: ${t.ok ? 'connected' : `${t.error}; WebView2 saw ${JSON.stringify(t.seen)}`}`);
  const out = r.result ?? {};
  check(
    r.ok && plain(out.label) === 'dark' && Math.abs(plain(out.score) - 0.9670524) < 1e-5,
    'the packaged application classifies with ONNX Runtime (dark, 0.96705, hand-computed)',
    r.ok ? `${plain(out.label)}, ${plain(out.score)}, port given through ${r.how}` : r.error,
  );
}

try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // The WebView2 profile can stay locked for a moment.
}
console.log(`\n${passed} of ${passed + failed} checks passed`);
process.exit(failed ? 1 : 0);
