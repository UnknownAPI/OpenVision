#!/usr/bin/env node
// Explicit acquisition of the pretrained verification models listed in
// manifest.json (M6.5). Nothing here runs during ordinary execution or the
// core tests: a developer or a CI job runs it on purpose.
//
//   node fixtures/pretrained/fetch.mjs              every artifact
//   node fixtures/pretrained/fetch.mjs squeezenet   artifacts whose id contains a word
//   node fixtures/pretrained/fetch.mjs --list       what the manifest holds
//   node fixtures/pretrained/fetch.mjs --verify     check the cache, download nothing
//
// The cache is OV_PRETRAINED_CACHE or fixtures/pretrained/cache (ignored by
// Git). Every file is checked against its pinned size and SHA-256 before it
// is kept; a mismatch deletes the download and fails. Archives are unpacked
// with the system `tar` into a folder named after the artifact.

import { createHash } from 'node:crypto';
import { createWriteStream, existsSync, mkdirSync, readFileSync, renameSync, rmSync, statSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { Readable } from 'node:stream';
import { pipeline } from 'node:stream/promises';

const here = dirname(fileURLToPath(import.meta.url));
const manifest = JSON.parse(readFileSync(join(here, 'manifest.json'), 'utf8'));
const cache = resolve(process.env.OV_PRETRAINED_CACHE ?? join(here, 'cache'));
const args = process.argv.slice(2);
const verifyOnly = args.includes('--verify');
const words = args.filter((a) => !a.startsWith('--'));

function sha256(path) {
  return createHash('sha256').update(readFileSync(path)).digest('hex');
}

function good(path, file) {
  return existsSync(path) && statSync(path).size === file.size && sha256(path) === file.sha256;
}

async function download(url, path) {
  const response = await fetch(url, { redirect: 'follow' });
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  await pipeline(Readable.fromWeb(response.body), createWriteStream(path));
}

if (args.includes('--list')) {
  for (const a of manifest.artifacts) {
    const size = a.files.reduce((n, f) => n + f.size, 0);
    console.log(`${a.id.padEnd(34)} ${a.role.padEnd(24)} ${(size / 1048576).toFixed(1).padStart(7)} MiB  ${a.task}`);
  }
  process.exit(0);
}

let failed = 0;
for (const artifact of manifest.artifacts) {
  if (words.length && !words.some((w) => artifact.id.includes(w))) continue;
  const folder = join(cache, artifact.id);
  mkdirSync(folder, { recursive: true });
  for (const file of artifact.files) {
    const path = join(folder, file.name);
    if (good(path, file)) {
      console.error(`ok       ${artifact.id}/${file.name}`);
    } else if (verifyOnly) {
      console.error(`missing  ${artifact.id}/${file.name}`);
      failed++;
      continue;
    } else {
      const partial = `${path}.part`;
      console.error(`fetching ${artifact.id}/${file.name} (${(file.size / 1048576).toFixed(1)} MiB) from ${file.url}`);
      try {
        await download(file.url, partial);
        const size = statSync(partial).size;
        const digest = sha256(partial);
        if (size !== file.size || digest !== file.sha256) {
          rmSync(partial, { force: true });
          throw new Error(`size ${size} sha256 ${digest}, expected ${file.size} ${file.sha256}`);
        }
        renameSync(partial, path);
      } catch (e) {
        console.error(`FAILED   ${artifact.id}/${file.name}: ${e.message}`);
        failed++;
        continue;
      }
    }
    if (file.unpack) {
      const into = join(folder, file.unpack);
      if (!existsSync(into)) {
        mkdirSync(into, { recursive: true });
        execFileSync('tar', ['-xzf', path, '-C', into], { stdio: 'inherit' });
      }
    }
  }
}
console.error(failed ? `${failed} file(s) failed` : `cache: ${cache}`);
process.exit(failed ? 1 : 0);
