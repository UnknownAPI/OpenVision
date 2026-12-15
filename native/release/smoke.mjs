#!/usr/bin/env node
// Smoke test of the release packages that native/release/release.mjs
// collected (docs/releasing.md), outside the developer environment: each is
// unpacked (or installed) into a temporary folder, and `ov` runs from there
// with an environment that names no ONNX Runtime and has no Rust, Node or
// repository on PATH.
//
//   node native/release/smoke.mjs --variant standard|full --version <version> --out <dir>
//
// The CLI archive: `ov --version` is the version; `ov backends` finds ONNX
// Runtime beside `ov` (full) or has none (standard); an example suite of the
// core passes, and for the full variant the ONNX Runtime and OpenCV suites
// too; on Linux, `ldd` finds every library. The application bundles: unpacked
// (Windows: NSIS installed silently, MSI extracted; macOS: the disk image
// mounted; Linux: deb and AppImage extracted), the executable is there and,
// for the full variant, the runtime library lies beside it and matches its
// digest. The application itself is not started here (no display on Linux
// and macOS runners); native/onnxruntime/smoke.mjs does that on Windows.

import { spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : fallback;
};
const variant = option('--variant');
const version = option('--version');
const out = resolve(option('--out', join(root, 'target', 'release-out')));
if (!['standard', 'full'].includes(variant) || !version) {
  console.error('usage: smoke.mjs --variant standard|full --version <version> --out <dir>');
  process.exit(2);
}
const full = variant === 'full';
const os = { win32: 'windows', linux: 'linux', darwin: 'macos' }[process.platform];
const arch = { x64: 'x64', arm64: process.platform === 'linux' ? 'aarch64' : 'arm64' }[process.arch];
const windows = os === 'windows';
const exe = windows ? '.exe' : '';
const suffix = `${version}-${os}-${arch}-${variant}`;
const runtime = { windows: 'onnxruntime.dll', linux: 'libonnxruntime.so', macos: 'libonnxruntime.dylib' }[os];
// The version of the programs: a development build's name carries more.
const cargoVersion = /^\s*version\s*=\s*"([^"]+)"/m.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8').split('[workspace.package]')[1] ?? '')?.[1];

let passed = 0;
let failed = 0;
function check(ok, what, detail = '') {
  if (ok) passed++;
  else failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? ` (${detail})` : ''}`);
}
const run = (cmd, argv, opts = {}) => spawnSync(cmd, argv, { encoding: 'utf8', maxBuffer: 1 << 26, ...opts });
const last = (r) => `${r.stderr || ''}${r.stdout || ''}`.trim().split('\n').pop()?.slice(0, 200) ?? '';
const digestMatches = (library) => {
  if (!existsSync(library) || !existsSync(`${library}.sha256`)) return false;
  const actual = `sha256:${createHash('sha256').update(readFileSync(library)).digest('hex')}`;
  return readFileSync(`${library}.sha256`, 'utf8').trim() === actual;
};
function runtimeBeside(dir, where, { digest = true } = {}) {
  const library = join(dir, runtime);
  if (!full) check(!existsSync(library), `${where}: no ONNX Runtime in the standard variant`);
  else if (digest) check(digestMatches(library), `${where}: ${runtime} beside the executable, matching its digest`, existsSync(library) ? (existsSync(`${library}.sha256`) ? 'the digest differs' : 'no .sha256') : 'missing');
  else check(existsSync(library) && !existsSync(`${library}.sha256`), `${where}: ${runtime} beside the executable, without a digest record`, existsSync(library) ? 'a .sha256 is there' : 'missing');
}

const work = mkdtempSync(join(tmpdir(), 'ov-release-smoke-'));
const examples = join(work, 'examples');
for (const dir of ['foreground-ratio', 'onnx-inference', 'opencv-edges']) cpSync(join(root, 'examples', dir), join(examples, dir), { recursive: true });

// A clean environment: what the system gives a user, nothing more.
const keep = windows
  ? ['SystemRoot', 'windir', 'SystemDrive', 'TEMP', 'TMP', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'ProgramData', 'ProgramFiles', 'ProgramFiles(x86)', 'COMPUTERNAME', 'USERNAME', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE']
  : ['HOME', 'USER', 'TMPDIR'];
const env = Object.fromEntries(keep.filter((k) => process.env[k] !== undefined).map((k) => [k, process.env[k]]));
env.PATH = windows ? `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}` : '/usr/bin:/bin';
const untar = (archive, dest) => (windows ? run(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-x', '-f', archive, '-C', dest]) : run('tar', ['-xzf', archive, '-C', dest]));

// 1. The command-line interface.
{
  const archive = join(out, `openvision-cli-${suffix}${windows ? '.zip' : '.tar.gz'}`);
  check(existsSync(archive), 'the CLI archive exists', archive);
  const dest = join(work, 'cli');
  mkdirSync(dest, { recursive: true });
  const r = untar(archive, dest);
  check(r.status === 0, 'the CLI archive unpacks', last(r));
  const dir = join(dest, `openvision-cli-${suffix}`);
  const ov = (argv) => run(join(dir, `ov${exe}`), argv, { cwd: work, env });
  let o = ov(['--version']);
  check(o.status === 0 && o.stdout.trim() === `ov ${cargoVersion}`, 'ov --version', o.stdout.trim() || last(o));
  o = ov(['backends', '--json']);
  let onnx = null;
  try {
    onnx = JSON.parse(o.stdout).backends.find((b) => b.id === 'openvision.onnx');
  } catch {
    check(false, 'ov backends --json prints JSON', last(o));
  }
  if (full) {
    check(onnx?.availability?.state === 'available', 'ov backends: ONNX Runtime is available', `${onnx?.availability?.state}: ${onnx?.availability?.detail}`);
    check(String(onnx?.availability?.detail ?? '').includes(join(dir, runtime)), 'ONNX Runtime is loaded from beside ov', String(onnx?.availability?.detail ?? '').slice(0, 200));
  } else {
    check(onnx?.availability?.state !== 'available', 'ov backends: no ONNX Runtime in the standard variant', String(onnx?.availability?.state));
  }
  runtimeBeside(dir, 'CLI archive');
  const suites = ['foreground-ratio/foreground_ratio'];
  if (full) suites.push('onnx-inference/classify_brightness', 'onnx-inference/onnx_inference', 'opencv-edges/opencv_edges');
  for (const suite of suites) {
    o = ov(['test', join(examples, `${suite}.ovtest.json`)]);
    check(o.status === 0, `ov test ${suite}`, last(o));
  }
  if (os === 'linux') {
    o = run('ldd', [join(dir, 'ov')]);
    check(o.status === 0 && !o.stdout.includes('not found'), 'ldd: every library of ov is found', o.stdout.split('\n').filter((l) => l.includes('not found')).join('; '));
  }
}

// 2. The application bundles.
const bundle = (ext) => join(out, `openvision-studio-${suffix}${ext}`);
if (windows) {
  const setup = bundle('-setup.exe');
  const nsis = join(work, 'nsis');
  // /D must come last and unquoted.
  const r = run(setup, ['/S', `/D=${nsis}`]);
  check(r.status === 0, 'the NSIS installer installs silently', last(r));
  check(existsSync(join(nsis, 'openvision-studio.exe')), 'NSIS: openvision-studio.exe installed');
  runtimeBeside(nsis, 'NSIS');
  if (existsSync(join(nsis, 'uninstall.exe'))) run(join(nsis, 'uninstall.exe'), ['/S']);
  const msi = join(work, 'msi');
  // Waited for through PowerShell: msiexec itself can return before an
  // administrative installation ends.
  const m = run('powershell', ['-NoProfile', '-Command', `$p = Start-Process msiexec -ArgumentList '/a', '"${bundle('.msi')}"', '/qn', 'TARGETDIR="${msi}"' -Wait -PassThru; exit $p.ExitCode`]);
  check(m.status === 0, 'the MSI extracts', last(m));
  const found = (function find(dir) {
    if (!existsSync(dir)) return null;
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      if (e.isFile() && e.name === 'openvision-studio.exe') return dir;
      if (e.isDirectory()) {
        const f = find(join(dir, e.name));
        if (f) return f;
      }
    }
    return null;
  })(msi);
  check(Boolean(found), 'MSI: openvision-studio.exe in the package');
  if (found) runtimeBeside(found, 'MSI');
} else if (os === 'macos') {
  const mount = join(work, 'dmg');
  const r = run('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', mount, bundle('.dmg')]);
  check(r.status === 0, 'the disk image mounts', last(r));
  const app = existsSync(mount) ? readdirSync(mount).find((f) => f.endsWith('.app')) : undefined;
  const macos = app ? join(mount, app, 'Contents', 'MacOS') : '';
  check(Boolean(app) && existsSync(join(macos, 'openvision-studio')), 'disk image: the application with its executable', app ?? 'no .app');
  if (app) runtimeBeside(macos, 'disk image');
  if (app && full) check(existsSync(join(mount, app, 'Contents', 'Resources', 'licences', 'THIRD-PARTY-NOTICES.txt')), 'disk image: third-party notices in Resources/licences');
  run('hdiutil', ['detach', mount]);
} else {
  const deb = join(work, 'deb');
  let r = run('dpkg-deb', ['-x', bundle('.deb'), deb]);
  check(r.status === 0, 'the deb package extracts', last(r));
  check(existsSync(join(deb, 'usr', 'bin', 'openvision-studio')), 'deb: /usr/bin/openvision-studio');
  runtimeBeside(join(deb, 'usr', 'bin'), 'deb');
  if (full) check(existsSync(join(deb, 'usr', 'share', 'doc', 'openvision-studio', 'licences', 'THIRD-PARTY-NOTICES.txt')), 'deb: third-party notices');
  const appimage = bundle('.AppImage');
  chmodSync(appimage, 0o755);
  const extracted = join(work, 'appimage');
  mkdirSync(extracted, { recursive: true });
  r = run(appimage, ['--appimage-extract'], { cwd: extracted, env: { ...env, APPIMAGE_EXTRACT_AND_RUN: '1' } });
  check(r.status === 0, 'the AppImage extracts', last(r));
  const usrBin = join(extracted, 'squashfs-root', 'usr', 'bin');
  check(existsSync(join(usrBin, 'openvision-studio')), 'AppImage: usr/bin/openvision-studio');
  // linuxdeploy rewrites the library's search path: no digest record there.
  runtimeBeside(usrBin, 'AppImage', { digest: false });
  const rpm = run('rpm', ['-qlp', bundle('.rpm')]);
  if (rpm.error) console.log(`skip the rpm package is not listed (no rpm tool on this system)`);
  else {
    check(rpm.status === 0 && rpm.stdout.includes('/usr/bin/openvision-studio'), 'rpm: /usr/bin/openvision-studio', last(rpm));
    check(full === rpm.stdout.includes(`/usr/bin/${runtime}`), `rpm: ${runtime} ${full ? 'beside' : 'not beside'} the executable`);
  }
}

try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // A file of the installed application can stay locked for a moment.
}
console.log(`\n${passed} of ${passed + failed} checks passed`);
process.exit(failed ? 1 : 0);
