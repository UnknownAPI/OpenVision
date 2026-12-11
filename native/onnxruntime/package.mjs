#!/usr/bin/env node
// Makes a portable AI-enabled OpenVision folder (ADR 0048, docs/onnxruntime.md):
// the release application and CLI built with `--features onnx`, the pinned
// ONNX Runtime library of this platform beside them (found there without
// any environment variable), its licence and third-party notices, and a
// description of what was packaged with SHA-256 digests. Each library gets
// `<library>.sha256`: ov-onnx refuses to load a packaged library that no
// longer matches it. Debug symbols, import libraries and headers are left
// out. Nothing is downloaded: run fetch.sh first.
//
//   node native/onnxruntime/package.mjs [--out <folder>] [--platform windows-x64]
//
// Needs `pnpm tauri build --no-bundle --features onnx` (apps/desktop) and
// `cargo build --release -p ov-cli --features onnx`. macOS is refused: inference
// on macOS arm64 (ONNX Runtime 1.30.1) is verified headless in CI, but a
// macOS package (app bundle layout, library paths, signing) is neither
// implemented nor verified (docs/onnxruntime.md).

import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const args = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : fallback;
};

function hostPlatform() {
  const arch = { x64: 'x64', arm64: process.platform === 'linux' ? 'aarch64' : 'arm64' }[process.arch];
  const os = { win32: 'windows', linux: 'linux', darwin: 'macos' }[process.platform];
  return `${os}-${arch}`;
}

const platform = option('--platform', hostPlatform());
if (platform.startsWith('macos')) {
  console.error(
    'macOS is not packaged: inference on macOS arm64 is verified headless in CI (ONNX Runtime 1.30.1), but a macOS package (bundle layout, library paths, signing) is not implemented or verified. See docs/onnxruntime.md.',
  );
  process.exit(2);
}
const manifest = JSON.parse(readFileSync(join(here, 'manifest.json'), 'utf8'));
const archive = manifest.archives[platform];
if (!archive) {
  console.error(`no pinned ONNX Runtime for ${platform}`);
  process.exit(2);
}
const version = archive.version ?? manifest.version;
const unpacked = join(here, 'dist', platform, archive.file.replace(/\.(zip|tgz)$/, ''));
const libDir = join(unpacked, 'lib');
if (!existsSync(libDir)) {
  console.error(`${libDir} is missing: run native/onnxruntime/fetch.sh first`);
  process.exit(2);
}
const windows = platform.startsWith('windows');
const exe = windows ? '.exe' : '';
const app = join(root, 'target', 'release', `openvision-studio${exe}`);
const cli = join(root, 'target', 'release', `ov${exe}`);
for (const file of [app, cli]) {
  if (!existsSync(file)) {
    console.error(`${file} is missing: build it in release with --features onnx first`);
    process.exit(2);
  }
}

const out = resolve(option('--out', join(root, 'target', 'package', `openvision-${platform}-onnx`)));
rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, 'licences', 'onnxruntime'), { recursive: true });

const sha256 = (file) => `sha256:${createHash('sha256').update(readFileSync(file)).digest('hex')}`;
const files = [];
function add(from, name, role) {
  const to = join(out, name);
  mkdirSync(dirname(to), { recursive: true });
  copyFileSync(from, to);
  files.push({ name: name.replace(/\\/g, '/'), role, bytes: statSync(to).size, sha256: sha256(to) });
  return to;
}

add(app, `openvision-studio${exe}`, 'application');
add(cli, `ov${exe}`, 'command-line interface');
// The runtime: the library and, on Windows, the shared provider library it
// loads for execution providers. No .pdb, .lib, headers or CMake files.
const libraries = readdirSync(libDir).filter((f) => (windows ? /\.dll$/i.test(f) : /^libonnxruntime.*\.so(\.\d+)*$/.test(f)));
for (const library of libraries) {
  const to = add(join(libDir, library), library, 'onnx runtime library');
  writeFileSync(`${to}.sha256`, `${sha256(to)}\n`);
}
// Windows: ONNX Runtime and the application need the Visual C++ runtime
// (MSVCP140, MSVCP140_1, VCRUNTIME140, VCRUNTIME140_1). Microsoft supports
// deploying it beside the application from Visual Studio's redistributable
// folder; it is copied from there (or --crt <folder>) when it exists, and
// the package says whether it was.
let crt = null;
if (windows) {
  crt = option('--crt', null) ?? findCrt();
  if (crt) {
    for (const dll of ['msvcp140.dll', 'msvcp140_1.dll', 'vcruntime140.dll', 'vcruntime140_1.dll']) {
      add(join(crt, dll), dll, 'visual c++ runtime (app-local)');
    }
  } else {
    console.warn('no Visual C++ redistributable folder found: the package needs the Visual C++ 2015-2022 runtime installed');
  }
}
add(join(unpacked, 'LICENSE'), join('licences', 'onnxruntime', 'LICENSE'), 'licence (MIT)');
add(join(unpacked, 'ThirdPartyNotices.txt'), join('licences', 'onnxruntime', 'ThirdPartyNotices.txt'), 'third-party notices');
for (const name of ['LICENSE', 'LICENSE-APACHE', 'NOTICE']) {
  if (existsSync(join(root, name))) add(join(root, name), join('licences', 'openvision', name), 'licence');
}

function findCrt() {
  const arch = platform.endsWith('arm64') ? 'arm64' : 'x64';
  const vs = join(process.env.ProgramFiles ?? 'C:/Program Files', 'Microsoft Visual Studio');
  const found = [];
  const list = (dir) => (existsSync(dir) ? readdirSync(dir) : []);
  for (const version of list(vs))
    for (const edition of list(join(vs, version))) {
      const redist = join(vs, version, edition, 'VC', 'Redist', 'MSVC');
      for (const tools of list(redist))
        for (const crtDir of list(join(redist, tools, arch)).filter((d) => /^Microsoft\.VC\d+\.CRT$/.test(d)))
          found.push(join(redist, tools, arch, crtDir));
    }
  return found.sort().pop() ?? null;
}

const description = {
  format: 'openvision.package',
  format_version: 1,
  platform,
  architecture: platform.split('-')[1],
  onnxruntime: {
    version,
    licence: manifest.licence,
    source: archive.source ?? manifest.source,
    archive: archive.file,
    archive_sha256: `sha256:${archive.sha256}`,
    providers: 'CPU (the official CPU package; no GPU provider is included)',
  },
  discovery: 'The library is loaded from beside the executable; OV_ONNXRUNTIME or ORT_DYLIB_PATH take precedence when set. A packaged library is checked against <library>.sha256 before it is loaded.',
  visual_cpp_runtime: windows ? (crt ? { deployed: 'app-local', from: crt.replace(/\\/g, '/').replace(/^.*Microsoft Visual Studio/, 'Microsoft Visual Studio') } : { deployed: false, required: 'Visual C++ 2015-2022 redistributable' }) : undefined,
  excluded: 'debug symbols (.pdb), import libraries (.lib), headers, CMake files',
  files,
};
writeFileSync(join(out, 'openvision-package.json'), `${JSON.stringify(description, null, 2)}\n`);
writeFileSync(
  join(out, 'README.txt'),
  [
    `OpenVision with ONNX Runtime ${version} (${platform}).`,
    '',
    'Start openvision-studio or ov from this folder: ONNX Runtime is found beside them,',
    'nothing has to be installed or set. Inference runs on the CPU.',
    'openvision-package.json lists every file with its SHA-256; licences/ holds the',
    "licences and ONNX Runtime's third-party notices.",
    windows ? 'Needs the Microsoft Edge WebView2 runtime (part of Windows 10 and 11).' : '',
    windows && crt ? 'msvcp140*.dll and vcruntime140*.dll are the Microsoft Visual C++ runtime, deployed beside the programs as Microsoft documents (Visual Studio redistributable files).' : '',
    '',
  ].join('\n'),
);
const total = files.reduce((a, f) => a + f.bytes, 0);
console.log(`${out}: ${files.length} files, ${(total / 1048576).toFixed(1)} MiB`);
