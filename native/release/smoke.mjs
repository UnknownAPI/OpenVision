#!/usr/bin/env node
// Smoke test of the release packages that native/release/release.mjs
// collected (docs/releasing.md), outside the developer environment.
//
//   node native/release/smoke.mjs --variant standard|full --version <version> --out <dir> [--stage <dir>]
//
// Every package is unpacked or installed into a temporary folder, and the `ov`
// it carries runs from there with an environment that names no ONNX Runtime
// and has only the system on PATH (no Rust, Node, repository or vcpkg tree):
// the CLI archive, the Windows NSIS installation and MSI, the application in
// the macOS disk image, and the Linux deb, rpm and AppImage. For each:
//
// - `ov --version` is the version of the sources;
// - discovery: `ov backends` loads ONNX Runtime from beside that `ov` (full)
//   or has none (standard);
// - core suites pass; full: ONNX Runtime inference suites, an OpenCV suite and
//   a workflow that segments with a model and measures with OpenCV pass;
//   standard: an OpenCV workflow is refused with an answer (exit 1 or 2), not
//   a crash;
// - full: the runtime library lies beside the executable with a matching
//   digest record (the AppImage: see below).
//
// The application itself, on Windows (NSIS installation and MSI): its
// headless check mode (`openvision-studio --check <workflow>`, the session
// and libraries the application uses, no window) runs, full, ONNX Runtime
// classification and OpenCV Canny edges with their known results, and the
// classification fails in a copy of the installation without the runtime
// library; standard, the foreground-ratio example, and an OpenCV workflow is
// refused with an answer. The installed applications are also started:
// Windows (NSIS) and Linux (deb, AppImage, under Xvfb) must open their
// window; macOS (disk image) must still run after 20 s. Nothing drives the
// user interface of a release build (docs/releasing.md).
//
// The AppImage: linuxdeploy rewrites the search path of each library it packs.
// The upstream library (verified against manifest.json when it was staged,
// --stage <dir>/upstream.json) and the AppImage's must differ only in the
// search path, section by section (elfDifferences); and the AppImage's own
// `ov` runs inference with that transformed library.

import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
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
const stage = resolve(option('--stage', join(root, 'target', 'release-stage')));
if (!['standard', 'full'].includes(variant) || !version) {
  console.error('usage: smoke.mjs --variant standard|full --version <version> --out <dir> [--stage <dir>]');
  process.exit(2);
}
const full = variant === 'full';
const os = { win32: 'windows', linux: 'linux', darwin: 'macos' }[process.platform];
const arch = { x64: 'x64', arm64: process.platform === 'linux' ? 'aarch64' : 'arm64' }[process.arch];
const windows = os === 'windows';
const exe = windows ? '.exe' : '';
const suffix = `${version}-${os}-${arch}-${variant}`;
const runtime = { windows: 'onnxruntime.dll', linux: 'libonnxruntime.so', macos: 'libonnxruntime.dylib' }[os];
const cargoVersion = /^\s*version\s*=\s*"([^"]+)"/m.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8').split('[workspace.package]')[1] ?? '')?.[1];

let passed = 0;
let failed = 0;
function check(ok, what, detail = '') {
  if (ok) passed++;
  else failed++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${what}${detail ? ` (${detail})` : ''}`);
}
const run = (cmd, argv, opts = {}) => spawnSync(cmd, argv, { encoding: 'utf8', maxBuffer: 1 << 26, ...opts });
const last = (r) => `${r.error?.message ?? ''}${r.stderr || ''}${r.stdout || ''}`.trim().split('\n').pop()?.slice(0, 200) ?? '';
const sha256 = (file) => `sha256:${createHash('sha256').update(readFileSync(file)).digest('hex')}`;
const sleep = (ms) => new Promise((done) => setTimeout(done, ms));

const work = mkdtempSync(join(tmpdir(), 'ov-release-smoke-'));
const examples = join(work, 'examples');
for (const dir of ['foreground-ratio', 'dimensional-inspection', 'onnx-inference', 'opencv-edges', 'hybrid-ai'])
  cpSync(join(root, 'examples', dir), join(examples, dir), { recursive: true });

// Workflows the application runs as they are opened: an example with the
// image of its first test case as the default input.
function withDefaultImage(dir, name, image) {
  const workflow = JSON.parse(readFileSync(join(examples, dir, `${name}.ovflow.json`), 'utf8'));
  workflow.inputs.image_path.default = image;
  const file = join(examples, dir, `${name}.app.ovflow.json`);
  writeFileSync(file, JSON.stringify(workflow, null, 2));
  return file;
}

// A clean environment: what the system gives a user, nothing more.
const keep = windows
  ? ['SystemRoot', 'windir', 'SystemDrive', 'TEMP', 'TMP', 'USERPROFILE', 'LOCALAPPDATA', 'APPDATA', 'ProgramData', 'ProgramFiles', 'ProgramFiles(x86)', 'COMPUTERNAME', 'USERNAME', 'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE']
  : ['HOME', 'USER', 'TMPDIR'];
const env = Object.fromEntries(keep.filter((k) => process.env[k] !== undefined).map((k) => [k, process.env[k]]));
env.PATH = windows ? `${process.env.SystemRoot}\\System32;${process.env.SystemRoot}` : '/usr/bin:/bin';
const fresh = (name) => {
  const dir = join(work, name);
  mkdirSync(dir, { recursive: true });
  return dir;
};

// What a package's own `ov` must do, run from where the package put it.
function exercise(dir, where, { digest = true } = {}) {
  const ovPath = join(dir, `ov${exe}`);
  if (!existsSync(ovPath)) return check(false, `${where}: ov beside the application`, ovPath);
  const ov = (argv) => run(ovPath, argv, { cwd: work, env });
  let o = ov(['--version']);
  check(o.status === 0 && o.stdout.trim() === `ov ${cargoVersion}`, `${where}: ov --version`, o.stdout.trim() || last(o));
  o = ov(['backends', '--json']);
  let onnx = null;
  try {
    onnx = JSON.parse(o.stdout).backends.find((b) => b.id === 'openvision.onnx');
  } catch {
    check(false, `${where}: ov backends --json prints JSON`, last(o));
  }
  const library = join(dir, runtime);
  const detail = String(onnx?.availability?.detail ?? '');
  if (full) {
    check(onnx?.availability?.state === 'available' && detail.includes(library), `${where}: ONNX Runtime discovered beside ov and loaded`, `${onnx?.availability?.state}: ${detail.slice(0, 200)}`);
    if (digest) {
      const record = existsSync(`${library}.sha256`) ? readFileSync(`${library}.sha256`, 'utf8').trim() : null;
      const ok = existsSync(library) && record === sha256(library);
      check(ok, `${where}: ${runtime} matches its digest record`, ok ? '' : !existsSync(library) ? 'missing' : record ? 'the digest differs' : 'no .sha256');
    }
  } else {
    check(onnx?.availability?.state !== 'available' && !existsSync(library), `${where}: no ONNX Runtime (standard)`, String(onnx?.availability?.state));
  }
  const suites = ['foreground-ratio/foreground_ratio', 'dimensional-inspection/dimensional_inspection'];
  if (full) suites.push('onnx-inference/onnx_inference', 'onnx-inference/classify_brightness', 'opencv-edges/opencv_edges', 'hybrid-ai/segment_and_measure');
  for (const suite of suites) {
    o = ov(['test', join(examples, `${suite}.ovtest.json`)]);
    check(o.status === 0, `${where}: ov test ${suite}`, last(o));
  }
  if (!full) {
    o = ov(['test', join(examples, 'opencv-edges', 'opencv_edges.ovtest.json')]);
    check(o.status === 1 || o.status === 2, `${where}: an OpenCV workflow is refused with an answer`, `exit ${o.status}${o.signal ? `, ${o.signal}` : ''}`);
  }
  if (os === 'linux') {
    o = run('ldd', [ovPath]);
    check(o.status === 0 && !o.stdout.includes('not found'), `${where}: ldd finds every library of ov`, o.stdout.split('\n').filter((l) => l.includes('not found')).join('; '));
  }
}

// The application's own check mode, run from where the package put it.
const plain = (v) => v?.value ?? v;
function appCheck(dir, where, { withoutRuntime = false } = {}) {
  const app = join(dir, 'openvision-studio.exe');
  const checkRun = (exe, workflow) => {
    const r = run(exe, ['--check', workflow], { cwd: work, env });
    let doc = null;
    try {
      doc = JSON.parse(r.stdout);
    } catch {
      // Reported below: no document.
    }
    return { status: r.status, doc, outputs: doc?.outputs ?? {}, why: doc?.error?.message ?? last(r) };
  };
  const edges = withDefaultImage('opencv-edges', 'opencv_edges', 'part.pgm');
  if (full) {
    const c = checkRun(app, join(examples, 'onnx-inference', 'classify_brightness.ovflow.json'));
    check(
      c.status === 0 && c.doc?.schema === 'openvision.desktop-check' && plain(c.outputs.label) === 'dark' && Math.abs(plain(c.outputs.score) - 0.9670524) < 1e-5,
      `${where}: the application classifies with the bundled ONNX Runtime (dark, 0.96705, hand-computed)`,
      `exit ${c.status}, ${plain(c.outputs.label)}, ${plain(c.outputs.score)}${c.status ? `, ${c.why}` : ''}`,
    );
    const e = checkRun(app, edges);
    check(e.status === 0 && plain(e.outputs.edge_pixels) === 122, `${where}: the application counts OpenCV Canny edges (122 px)`, `exit ${e.status}, ${plain(e.outputs.edge_pixels)}${e.status ? `, ${e.why}` : ''}`);
    if (withoutRuntime) {
      // The same installation without the runtime library: the
      // classification must fail, so the library beside the application is
      // what ran it.
      const bare = join(work, `${where.replace(/\W+/g, '-')}-without-runtime`);
      cpSync(dir, bare, { recursive: true, filter: (from) => !/onnxruntime[^\\/]*\.dll(\.sha256)?$/i.test(from) });
      const b = checkRun(join(bare, 'openvision-studio.exe'), join(examples, 'onnx-inference', 'classify_brightness.ovflow.json'));
      check((b.status === 1 || b.status === 2) && Boolean(b.doc?.schema), `${where}: without the library beside it, the application's classification fails (the bundled library is the one used)`, `exit ${b.status}: ${b.why}`.slice(0, 200));
    }
  } else {
    const c = checkRun(app, withDefaultImage('foreground-ratio', 'foreground_ratio', 'sample.ppm'));
    check(c.status === 0 && c.doc?.schema === 'openvision.desktop-check' && plain(c.outputs.foreground_pixels) === 12 && Math.abs(plain(c.outputs.ratio) - 0.75) < 1e-12, `${where}: the application runs the foreground-ratio example (12 px, 0.75)`, `exit ${c.status}, ${plain(c.outputs.foreground_pixels)}, ${plain(c.outputs.ratio)}${c.status ? `, ${c.why}` : ''}`);
    const e = checkRun(app, edges);
    check((e.status === 1 || e.status === 2) && Boolean(e.doc?.schema), `${where}: the application refuses an OpenCV workflow with an answer`, `exit ${e.status}, ${e.doc?.schema}: ${e.why}`.slice(0, 200));
  }
}

// Starts an application and waits for its window (or, without a way to see
// windows, checks that it still runs).
async function starts(command, argv, where, { cwd, extraEnv = {}, window }) {
  const app = spawn(command, argv, { cwd: cwd ?? work, env: { ...env, ...extraEnv }, stdio: 'ignore' });
  let seen = '';
  for (let waited = 0; waited < 60_000 && app.exitCode === null && !seen; waited += 2000) {
    await sleep(2000);
    if (window) seen = window(app.pid);
    else if (waited >= 20_000) seen = 'running after 20 s';
  }
  check(app.exitCode === null && Boolean(seen), `${where}: the application starts${window ? ' and opens its window' : ' and keeps running'}`, app.exitCode === null ? seen || 'no window within 60 s' : `exited with ${app.exitCode}`);
  app.kill();
  await sleep(1500);
}

// What separates a transformed ELF library from its upstream file, beyond a
// changed search path: patchelf (linuxdeploy's own) may move tables and add
// segments, so the files are compared by section, not byte for byte. Every
// section of the upstream file must be in the transformed one with the same
// contents, except .dynstr, which may only be extended (the new search path
// appended), and .dynamic, whose entries must be the same but the search path
// and the string table's place and size. Section headers and the section-name
// table may differ (patchelf adds sections).
function elfDifferences(upstreamFile, transformedFile) {
  const parse = (file) => {
    const b = readFileSync(file);
    if (b.readUInt32BE(0) !== 0x7f454c46 || b[4] !== 2 || b[5] !== 1) throw new Error(`${file}: not a little-endian ELF64 file`);
    const shoff = Number(b.readBigUInt64LE(0x28));
    const shentsize = b.readUInt16LE(0x3a);
    const shnum = b.readUInt16LE(0x3c);
    const shstrndx = b.readUInt16LE(0x3e);
    const headers = [];
    for (let i = 0; i < shnum; i++) {
      const o = shoff + i * shentsize;
      headers.push({ nameOff: b.readUInt32LE(o), type: b.readUInt32LE(o + 4), offset: Number(b.readBigUInt64LE(o + 0x18)), size: Number(b.readBigUInt64LE(o + 0x20)) });
    }
    const names = headers[shstrndx];
    const name = (off) => {
      const start = names.offset + off;
      return b.toString('latin1', start, b.indexOf(0, start));
    };
    const sections = new Map();
    for (const h of headers) if (h.type !== 0) sections.set(name(h.nameOff), h.type === 8 ? Buffer.alloc(0) : b.subarray(h.offset, h.offset + h.size));
    return sections;
  };
  const up = parse(upstreamFile);
  const tr = parse(transformedFile);
  const out = [];
  for (const [name, bytes] of up) {
    if (name === '.shstrtab' || name === '.dynamic') continue;
    const other = tr.get(name);
    if (!other) out.push(`${name} missing`);
    else if (name === '.dynstr') {
      if (!other.subarray(0, bytes.length).equals(bytes)) out.push('.dynstr changed, not only extended');
    } else if (!other.equals(bytes)) out.push(`${name} differs`);
  }
  // Dynamic entries: (tag, value) pairs, strings read from .dynstr.
  const entries = (sections) => {
    const d = sections.get('.dynamic');
    const strings = sections.get('.dynstr');
    const list = [];
    for (let o = 0; o + 16 <= d.length; o += 16) {
      const tag = Number(d.readBigInt64LE(o));
      const value = d.readBigUInt64LE(o + 8);
      if (tag === 0) break;
      // DT_NEEDED, DT_SONAME, DT_RPATH, DT_RUNPATH name strings.
      const text = [1, 14, 15, 29].includes(tag) ? strings.toString('latin1', Number(value), strings.indexOf(0, Number(value))) : String(value);
      list.push([tag, text]);
    }
    return list;
  };
  // DT_RPATH, DT_RUNPATH, DT_STRTAB, DT_STRSZ may change.
  const kept = (list) => list.filter(([tag]) => ![15, 29, 5, 10].includes(tag)).map(([t, v]) => `${t}=${v}`);
  const a = kept(entries(up));
  const b = kept(entries(tr));
  if (a.join('|') !== b.join('|')) out.push(`dynamic entries differ: upstream [${a.filter((x) => !b.includes(x)).join(', ')}], AppImage [${b.filter((x) => !a.includes(x)).join(', ')}]`);
  return out;
}

// 1. The CLI archive.
{
  const archive = join(out, `openvision-cli-${suffix}${windows ? '.zip' : '.tar.gz'}`);
  const dest = fresh('cli');
  const r = windows ? run(join(process.env.SystemRoot, 'System32', 'tar.exe'), ['-x', '-f', archive, '-C', dest]) : run('tar', ['-xzf', archive, '-C', dest]);
  check(r.status === 0, 'the CLI archive unpacks', last(r));
  exercise(join(dest, `openvision-cli-${suffix}`), 'CLI archive');
}

// 2. The application packages.
const bundle = (ext) => join(out, `openvision-studio-${suffix}${ext}`);
if (windows) {
  const nsis = fresh('nsis');
  // /D must come last and unquoted.
  const r = run(bundle('-setup.exe'), ['/S', `/D=${nsis}`]);
  check(r.status === 0 && existsSync(join(nsis, 'openvision-studio.exe')), 'NSIS: installs silently, openvision-studio.exe installed', last(r));
  exercise(nsis, 'NSIS installation');
  appCheck(nsis, 'NSIS installation', { withoutRuntime: true });
  await starts(join(nsis, 'openvision-studio.exe'), [], 'NSIS installation', {
    extraEnv: { WEBVIEW2_USER_DATA_FOLDER: join(work, 'webview') },
    window: (pid) => run('powershell', ['-NoProfile', '-Command', `(Get-Process -Id ${pid} -ErrorAction SilentlyContinue).MainWindowTitle`]).stdout.trim() === 'OpenVision Studio' && 'window "OpenVision Studio"',
  });
  if (existsSync(join(nsis, 'uninstall.exe'))) run(join(nsis, 'uninstall.exe'), ['/S']);
  // An administrative installation extracts the MSI; waited for through
  // PowerShell, as msiexec itself can return before it ends.
  const msi = fresh('msi');
  const m = run('powershell', ['-NoProfile', '-Command', `$p = Start-Process msiexec -ArgumentList '/a', '"${bundle('.msi')}"', '/qn', 'TARGETDIR="${msi}"' -Wait -PassThru; exit $p.ExitCode`]);
  const found = (function find(dir) {
    for (const e of existsSync(dir) ? readdirSync(dir, { withFileTypes: true }) : []) {
      if (e.isFile() && e.name === 'openvision-studio.exe') return dir;
      if (e.isDirectory()) {
        const f = find(join(dir, e.name));
        if (f) return f;
      }
    }
    return null;
  })(msi);
  check(m.status === 0 && Boolean(found), 'MSI: extracts, with openvision-studio.exe', last(m));
  if (found) {
    exercise(found, 'MSI');
    appCheck(found, 'MSI');
  }
} else if (os === 'macos') {
  const mount = join(work, 'dmg');
  const r = run('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', mount, bundle('.dmg')]);
  const app = existsSync(mount) ? readdirSync(mount).find((f) => f.endsWith('.app')) : undefined;
  const macos = app ? join(mount, app, 'Contents', 'MacOS') : '';
  check(r.status === 0 && Boolean(app) && existsSync(join(macos, 'openvision-studio')), 'disk image: mounts, with the application', last(r) || app);
  if (app) {
    exercise(macos, 'disk image');
    if (full) check(existsSync(join(mount, app, 'Contents', 'Resources', 'licences', 'THIRD-PARTY-NOTICES.txt')), 'disk image: third-party notices in Resources/licences');
    await starts(join(macos, 'openvision-studio'), [], 'disk image', {});
  }
  run('hdiutil', ['detach', mount]);
} else {
  // A display for the applications: Xvfb, and xwininfo to see their windows.
  const display = ':93';
  const xvfb = spawn('Xvfb', [display, '-screen', '0', '1600x1000x24'], { stdio: 'ignore' });
  await sleep(2000);
  const window = () => (run('xwininfo', ['-display', display, '-root', '-tree']).stdout ?? '').includes('"OpenVision Studio"') && 'window "OpenVision Studio"';
  const x = { DISPLAY: display, WEBKIT_DISABLE_DMABUF_RENDERER: '1' };

  const deb = fresh('deb');
  let r = run('dpkg-deb', ['-x', bundle('.deb'), deb]);
  const debBin = join(deb, 'usr', 'bin');
  check(r.status === 0 && existsSync(join(debBin, 'openvision-studio')), 'deb: extracts, with /usr/bin/openvision-studio', last(r));
  exercise(debBin, 'deb');
  if (full) check(existsSync(join(deb, 'usr', 'share', 'doc', 'openvision-studio', 'licences', 'THIRD-PARTY-NOTICES.txt')), 'deb: third-party notices');
  await starts(join(debBin, 'openvision-studio'), [], 'deb', { extraEnv: x, window });

  const rpm = fresh('rpm');
  r = run('bash', ['-c', 'rpm2cpio "$1" | cpio -idm --quiet', 'rpm', bundle('.rpm')], { cwd: rpm });
  check(r.status === 0 && existsSync(join(rpm, 'usr', 'bin', 'openvision-studio')), 'rpm: extracts, with /usr/bin/openvision-studio', last(r));
  exercise(join(rpm, 'usr', 'bin'), 'rpm');

  const appimage = bundle('.AppImage');
  chmodSync(appimage, 0o755);
  const extracted = fresh('appimage');
  r = run(appimage, ['--appimage-extract'], { cwd: extracted, env: { ...env, APPIMAGE_EXTRACT_AND_RUN: '1' } });
  const usrBin = join(extracted, 'squashfs-root', 'usr', 'bin');
  check(r.status === 0 && existsSync(join(usrBin, 'openvision-studio')), 'AppImage: extracts, with usr/bin/openvision-studio', last(r));
  // linuxdeploy rewrites the search path of each library it packs: the
  // library there carries no digest record, and its integrity is shown
  // against the upstream library instead.
  exercise(usrBin, 'AppImage', { digest: false });
  if (full) {
    const library = join(usrBin, runtime);
    const upstream = JSON.parse(readFileSync(join(stage, 'upstream.json'), 'utf8'));
    const staged = join(stage, 'runtime', runtime);
    check(sha256(staged) === upstream.libraries[runtime], 'AppImage: the upstream library is the one recorded from the verified archive', `${upstream.archive}, ${upstream.archive_sha256}`);
    check(!existsSync(`${library}.sha256`), 'AppImage: no digest record beside the transformed library');
    const rpath = run('patchelf', ['--print-rpath', library]).stdout?.trim() ?? '';
    const diff = elfDifferences(staged, library);
    check(
      diff.length === 0,
      'AppImage: its library is the upstream library with only its search path changed',
      diff.length ? diff.join('; ').slice(0, 400) : `every section of the upstream library unchanged, .dynstr extended, dynamic entries equal but the search path "${rpath}"`,
    );
  }
  await starts(appimage, [], 'AppImage', { cwd: extracted, extraEnv: { ...x, APPIMAGE_EXTRACT_AND_RUN: '1' }, window });
  xvfb.kill();
}

try {
  rmSync(work, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 });
} catch {
  // A file of the installed application can stay locked for a moment.
}
console.log(`\n${passed} of ${passed + failed} checks passed`);
process.exit(failed ? 1 : 0);
