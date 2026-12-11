#!/usr/bin/env node
// Fetches a pinned plugin execution provider for ONNX Runtime (manifest.json,
// `execution_providers`) from nuget.org, verifies the package's size and the
// SHA-512 nuget.org records for it, and extracts this platform's library
// and its companions under native/onnxruntime/dist/<platform>/ep-<name>/.
// Run it explicitly; nothing in OpenVision's build or run downloads anything.
//
//   node native/onnxruntime/fetch-ep.mjs webgpu [platform]
//
// Prints the library path; OV_ONNXRUNTIME_EP_WEBGPU (env.sh sets it when the
// file exists) tells ov-onnx to register it.

import { createHash } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const [name, platformArg] = process.argv.slice(2);
const manifest = JSON.parse(readFileSync(join(here, 'manifest.json'), 'utf8'));
const ep = manifest.execution_providers?.[name];
if (!ep) {
  console.error(`no execution provider '${name}' in manifest.json (${Object.keys(manifest.execution_providers ?? {}).join(', ')})`);
  process.exit(2);
}
const platform = platformArg ?? `${{ win32: 'windows', linux: 'linux', darwin: 'macos' }[process.platform]}-${process.arch === 'x64' ? 'x64' : process.platform === 'linux' ? 'aarch64' : 'arm64'}`;
const target = ep.platforms[platform];
if (!target) {
  console.error(`${ep.package} ${ep.version} is not pinned for ${platform}`);
  process.exit(2);
}
const cache = join(here, 'dist', 'archives');
mkdirSync(cache, { recursive: true });
const archive = join(cache, ep.file);
const verify = () =>
  existsSync(archive) &&
  statSync(archive).size === ep.size &&
  createHash('sha512').update(readFileSync(archive)).digest('base64') === ep.sha512_base64;
if (!verify()) {
  console.error(`fetching ${ep.url}`);
  const r = await fetch(ep.url);
  if (!r.ok) {
    console.error(`HTTP ${r.status}`);
    process.exit(2);
  }
  writeFileSync(`${archive}.part`, Buffer.from(await r.arrayBuffer()));
  renameSync(`${archive}.part`, archive);
  if (!verify()) {
    rmSync(archive);
    console.error(`verification failed: ${ep.file} removed`);
    process.exit(2);
  }
}
const out = join(here, 'dist', platform, `ep-${name}`);
const scratch = `${out}.unpack`;
rmSync(out, { recursive: true, force: true });
rmSync(scratch, { recursive: true, force: true });
mkdirSync(scratch, { recursive: true });
const tar = process.platform === 'win32' ? join(process.env.SystemRoot, 'System32', 'tar.exe') : 'unzip';
const args = process.platform === 'win32' ? ['-xf', archive, '-C', scratch] : ['-q', archive, '-d', scratch];
const x = spawnSync(tar, args, { stdio: 'inherit' });
if (x.status !== 0) process.exit(2);
mkdirSync(out, { recursive: true });
for (const file of [target.library, ...target.companions]) {
  mkdirSync(dirname(join(out, file)), { recursive: true });
  cpSync(join(scratch, target.runtime, file), join(out, file));
}
for (const file of ['LICENSE', 'ThirdPartyNotices.txt', 'README.md']) cpSync(join(scratch, file), join(out, file));
rmSync(scratch, { recursive: true, force: true });
console.log(join(out, target.library));
