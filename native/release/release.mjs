#!/usr/bin/env node
// Prepares and collects the release packages of one platform and variant
// (docs/releasing.md, .github/workflows/release.yml).
//
//   node native/release/release.mjs stage   --variant standard|full --stage <dir>
//   node native/release/release.mjs collect --variant standard|full --version <v> --stage <dir> --out <dir> [--portable <folder>]
//
// stage (after `cargo build --release -p ov-cli`, before `pnpm tauri build`):
// copies `ov` as a sidecar of the application, so that every bundle installs
// the CLI beside the application's executable. For the full variant also the
// pinned ONNX Runtime library of this platform, after checking the archive it
// came from against native/onnxruntime/manifest.json once more, with a
// `<library>.sha256` digest that ov-onnx checks before loading it
// (upstream.json records both digests), its licence and notices, and the
// copyright files vcpkg installed with the statically linked OpenCV
// (OV_OPENCV_ROOT). It writes <dir>/tauri.release.json, a Tauri configuration
// merged with `--config` that puts all this beside the executable in every
// bundle (ov-onnx looks there, and nowhere on the system's library path).
//
// collect (after the build): copies the Tauri bundles of target/release/bundle
// to <out> under names that state version, OS, architecture and variant, and
// packs `ov` (with, for the full variant, the runtime library and notices of
// <dir>) into openvision-cli-<version>-<os>-<arch>-<variant>.zip / .tar.gz.
// --portable packs a folder of native/onnxruntime/package.mjs as
// openvision-<version>-<os>-<arch>-<variant>-portable.zip / .tar.gz.
//
// Nothing is downloaded.

import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = resolve(here, '../..');
const [command, ...args] = process.argv.slice(2);
const option = (name, fallback) => {
  const i = args.indexOf(name);
  return i >= 0 ? args[i + 1] : fallback;
};
function fail(message) {
  console.error(message);
  process.exit(2);
}

const os = { win32: 'windows', linux: 'linux', darwin: 'macos' }[process.platform];
const arch = { x64: 'x64', arm64: process.platform === 'linux' ? 'aarch64' : 'arm64' }[process.arch];
const windows = os === 'windows';
const exe = windows ? '.exe' : '';
const variant = option('--variant');
if (command && !['standard', 'full'].includes(variant)) fail('--variant standard|full');
const posix = (p) => p.replace(/\\/g, '/');
const sha256 = (file) => `sha256:${createHash('sha256').update(readFileSync(file)).digest('hex')}`;
function copy(from, to) {
  mkdirSync(dirname(to), { recursive: true });
  // realpath: a symbolic link (libonnxruntime.so → .so.1.x) is copied as the file.
  copyFileSync(realpathSync(from), to);
  return to;
}

if (command === 'stage') stage();
else if (command === 'collect') collect();
else fail('usage: release.mjs stage|collect --variant standard|full ...');

function stage() {
  const dir = resolve(option('--stage', join(root, 'target', 'release-stage')));
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });

  // `ov` as a sidecar: Tauri takes <name>-<target triple> and installs it as
  // <name> beside the application's executable.
  const triple = /host: (\S+)/.exec(spawnSync('rustc', ['-vV'], { encoding: 'utf8' }).stdout ?? '')?.[1];
  if (!triple) fail('rustc -vV names no host triple');
  const cli = join(root, 'target', 'release', `ov${exe}`);
  if (!existsSync(cli)) fail(`${cli} is missing: cargo build --release -p ov-cli first`);
  copy(cli, join(dir, 'bin', `ov-${triple}${exe}`));
  const bundle = { externalBin: [posix(join(dir, 'bin', 'ov'))] };
  if (variant === 'standard') {
    writeFileSync(join(dir, 'tauri.release.json'), `${JSON.stringify({ bundle }, null, 2)}\n`);
    console.log(join(dir, 'tauri.release.json'));
    return;
  }

  // ONNX Runtime: the library ov-onnx loads (and, on Windows, the provider
  // library beside it), each with the digest ov-onnx checks.
  const manifest = JSON.parse(readFileSync(join(root, 'native', 'onnxruntime', 'manifest.json'), 'utf8'));
  const platform = `${os}-${arch}`;
  const archive = manifest.archives[platform];
  if (!archive) fail(`no pinned ONNX Runtime for ${platform}`);
  const unpacked = join(root, 'native', 'onnxruntime', 'dist', platform, archive.file.replace(/\.(zip|tgz)$/, ''));
  if (!existsSync(join(unpacked, archive.library))) fail(`${unpacked} is missing: run native/onnxruntime/fetch.sh first`);
  // The archive once more against the pinned digest (fetch.sh checked it when
  // it unpacked it), and what is taken from it recorded.
  const archiveFile = join(root, 'native', 'onnxruntime', 'dist', 'archives', archive.file);
  if (!existsSync(archiveFile) || sha256(archiveFile) !== `sha256:${archive.sha256}`) fail(`${archiveFile} does not match the SHA-256 of manifest.json`);
  const libDir = join(unpacked, 'lib');
  const libraries = windows ? readdirSync(libDir).filter((f) => /\.dll$/i.test(f)) : [basename(archive.library)];
  const runtime = [];
  for (const library of libraries) {
    const to = copy(join(libDir, library), join(dir, 'runtime', library));
    writeFileSync(`${to}.sha256`, `${sha256(to)}\n`);
    runtime.push(library, `${library}.sha256`);
  }

  // Notices: ONNX Runtime's, and those vcpkg installed with OpenCV and the
  // libraries linked into it (share/<port>/copyright).
  const notices = [];
  copy(join(unpacked, 'LICENSE'), join(dir, 'licences', 'onnxruntime', 'LICENSE'));
  copy(join(unpacked, 'ThirdPartyNotices.txt'), join(dir, 'licences', 'onnxruntime', 'ThirdPartyNotices.txt'));
  notices.push(['ONNX Runtime ' + (archive.version ?? manifest.version) + ' (loaded at run time)', join(unpacked, 'LICENSE')]);
  const opencv = process.env.OV_OPENCV_ROOT;
  if (!opencv || !existsSync(join(opencv, 'share'))) fail('OV_OPENCV_ROOT names no vcpkg install tree (setup-opencv sets it)');
  for (const port of readdirSync(join(opencv, 'share')).sort()) {
    const file = join(opencv, 'share', port, 'copyright');
    if (!existsSync(file)) continue;
    copy(file, join(dir, 'licences', 'opencv', `${port}.txt`));
    notices.push([`${port} (statically linked, from the vcpkg manifest native/opencv/vcpkg.json)`, file]);
  }
  if (!notices.some(([what]) => what.startsWith('opencv'))) fail('the OpenCV install tree holds no share/opencv*/copyright');
  writeFileSync(
    join(dir, 'licences', 'THIRD-PARTY-NOTICES.txt'),
    [
      'OpenVision, full variant: third-party software in this package.',
      'ONNX Runtime is a separate library beside the programs; OpenCV and the libraries',
      "vcpkg built with it are linked into them. Each notice follows; ONNX Runtime's own",
      'third-party notices are in licences/onnxruntime/ThirdPartyNotices.txt.',
      '',
      ...notices.flatMap(([what, file]) => ['='.repeat(78), what, '='.repeat(78), readFileSync(file, 'utf8').trimEnd(), '']),
    ].join('\n'),
  );
  const licences = listFiles(join(dir, 'licences'));

  writeFileSync(
    join(dir, 'upstream.json'),
    `${JSON.stringify(
      {
        archive: archive.file,
        archive_sha256: `sha256:${archive.sha256}`,
        archive_verified: 'against native/onnxruntime/manifest.json',
        libraries: Object.fromEntries(libraries.map((l) => [l, sha256(join(dir, 'runtime', l))])),
      },
      null,
      2,
    )}\n`,
  );

  // Where each bundle puts them: the library beside the executable.
  const src = (rel) => posix(join(dir, rel));
  if (windows) {
    // Resources go to the installation folder, which holds the executable.
    bundle.resources = Object.fromEntries([
      ...runtime.map((f) => [src(`runtime/${f}`), f]),
      ...licences.map((f) => [src(`licences/${f}`), `licences/${f}`]),
    ]);
  } else if (os === 'macos') {
    // Paths below Contents/ of the .app; the executable is in Contents/MacOS.
    bundle.macOS = {
      files: Object.fromEntries([
        ...runtime.map((f) => [`MacOS/${f}`, src(`runtime/${f}`)]),
        ...licences.map((f) => [`Resources/licences/${f}`, src(`licences/${f}`)]),
      ]),
    };
  } else {
    // The executable is /usr/bin/openvision-studio in every Linux bundle.
    const files = Object.fromEntries([
      ...runtime.map((f) => [`/usr/bin/${f}`, src(`runtime/${f}`)]),
      ...licences.map((f) => [`/usr/share/doc/openvision-studio/licences/${f}`, src(`licences/${f}`)]),
    ]);
    // linuxdeploy rewrites the search path of every library in the AppImage,
    // so the library there cannot match a digest taken before; the image is
    // read-only and checksummed as a whole, and carries no record.
    const appimage = Object.fromEntries(Object.entries(files).filter(([to]) => !to.endsWith('.sha256')));
    bundle.linux = { deb: { files }, rpm: { files }, appimage: { files: appimage } };
  }
  writeFileSync(join(dir, 'tauri.release.json'), `${JSON.stringify({ bundle }, null, 2)}\n`);
  writeFileSync(join(dir, 'runtime.json'), `${JSON.stringify({ platform, runtime }, null, 2)}\n`);
  console.log(join(dir, 'tauri.release.json'));
}

function listFiles(dir, prefix = '') {
  return readdirSync(join(dir, prefix), { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? listFiles(dir, posix(join(prefix, e.name))) : [posix(join(prefix, e.name))],
  );
}

function pack(folder, outFile) {
  rmSync(outFile, { force: true });
  const parent = dirname(folder);
  const name = basename(folder);
  // Windows' own bsdtar writes zip; elsewhere a gzipped tar keeps permissions.
  const r = windows
    ? spawnSync(join(process.env.SystemRoot ?? 'C:/Windows', 'System32', 'tar.exe'), ['-a', '-c', '-f', outFile, '-C', parent, name], { stdio: 'inherit' })
    : spawnSync('tar', ['-czf', outFile, '-C', parent, name], { stdio: 'inherit' });
  if (r.status !== 0) fail(`packing ${folder} failed`);
  console.log(outFile);
}

function collect() {
  const version = option('--version');
  if (!version) fail('--version <version>');
  const stageDir = resolve(option('--stage', join(root, 'target', 'release-stage')));
  const out = resolve(option('--out', join(root, 'target', 'release-out')));
  const suffix = `${version}-${os}-${arch}-${variant}`;
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });

  // The Tauri bundles.
  const bundleDir = join(root, 'target', 'release', 'bundle');
  const kinds = [
    ['nsis', /\.exe$/, '-setup.exe'],
    ['msi', /\.msi$/, '.msi'],
    ['dmg', /\.dmg$/, '.dmg'],
    ['deb', /\.deb$/, '.deb'],
    ['rpm', /\.rpm$/, '.rpm'],
    ['appimage', /\.AppImage$/, '.AppImage'],
  ];
  let bundles = 0;
  for (const [kind, pattern, ext] of kinds) {
    const dir = join(bundleDir, kind);
    if (!existsSync(dir)) continue;
    const found = readdirSync(dir).filter((f) => pattern.test(f));
    if (found.length !== 1) fail(`${dir}: expected one ${ext} bundle, found ${found.length}`);
    copy(join(dir, found[0]), join(out, `openvision-studio-${suffix}${ext}`));
    console.log(join(out, `openvision-studio-${suffix}${ext}`));
    bundles++;
  }
  if (!bundles) fail(`no bundle in ${bundleDir}`);

  // The command-line interface.
  const cliName = `openvision-cli-${suffix}`;
  const work = join(root, 'target', 'release-cli');
  const cli = join(work, cliName);
  rmSync(work, { recursive: true, force: true });
  copy(join(root, 'target', 'release', `ov${exe}`), join(cli, `ov${exe}`));
  copy(join(root, 'LICENSE'), join(cli, 'LICENSE'));
  const full = variant === 'full';
  if (full) {
    for (const f of listFiles(join(stageDir, 'runtime'))) copy(join(stageDir, 'runtime', f), join(cli, f));
    for (const f of listFiles(join(stageDir, 'licences'))) copy(join(stageDir, 'licences', f), join(cli, 'licences', f));
  }
  writeFileSync(
    join(cli, 'README.txt'),
    [
      `OpenVision command-line interface ${version} (${os} ${arch}, ${variant} variant).`,
      '',
      full
        ? 'Built with OpenCV (linked in) and ONNX Runtime (the library beside `ov`, checked against its .sha256 file before it is loaded). Keep the files together. licences/ holds the third-party notices.'
        : 'The default build: no OpenCV nodes and no ONNX Runtime inference (the full variant has both).',
      'Run `ov --help`; `ov backends` says which inference backends are available.',
      windows ? 'Needs the Microsoft Visual C++ 2015-2022 runtime (installed on most Windows systems).' : '',
      os === 'macos' ? 'Not signed or notarised: macOS quarantines downloaded files (xattr -dr com.apple.quarantine <folder>).' : '',
      '',
    ].join('\n'),
  );
  pack(cli, join(out, `${cliName}${windows ? '.zip' : '.tar.gz'}`));

  const portable = option('--portable');
  if (portable) {
    const named = join(work, `openvision-${suffix}-portable`);
    cpSync(resolve(portable), named, { recursive: true });
    pack(named, join(out, `openvision-${suffix}-portable${windows ? '.zip' : '.tar.gz'}`));
  }
}
