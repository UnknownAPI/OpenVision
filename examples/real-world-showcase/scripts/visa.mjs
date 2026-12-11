#!/usr/bin/env node
// Reproducible acquisition of the VisA dataset (CC BY 4.0) for the
// real-world showcase. Nothing here is needed by the core tests, and no
// image is committed: everything goes into the cache
// (OV_SHOWCASE_CACHE, default examples/real-world-showcase/cache).
//
//   node visa.mjs plan                      sizes, disk space, what is cached
//   node visa.mjs fetch                     the archive (1.93 GB, resumable) and the split file
//   node visa.mjs extract [--categories a,b]  selected categories, safely
//   node visa.mjs subsets                   the quick, evaluation and extended profiles
//   node visa.mjs all                       fetch, extract, subsets
//
// Safety: members are written only below cache/visa/extracted/<category>/,
// regular files only (no links, devices or directories outside it), no
// absolute paths or "..", no overwriting of a file with different content.

import { createHash } from "node:crypto";
import {
  createReadStream, createWriteStream, existsSync, mkdirSync, readFileSync,
  renameSync, statSync, statfsSync, writeFileSync, openSync, readSync, closeSync,
} from "node:fs";
import { dirname, join, resolve, sep, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { Readable } from "node:stream";
import { pipeline } from "node:stream/promises";

const here = dirname(fileURLToPath(import.meta.url));
const showcase = resolve(here, "..");
const manifest = JSON.parse(readFileSync(join(showcase, "datasets", "visa.manifest.json"), "utf8"));
const cache = resolve(process.env.OV_SHOWCASE_CACHE ?? join(showcase, "cache"));
const visaDir = join(cache, "visa");
const archivePath = join(visaDir, manifest.archive.name);
const extractedDir = join(visaDir, "extracted");
const splitPath = join(visaDir, manifest.split.name);

function fail(message) {
  console.error(`visa: ${message}`);
  process.exit(2);
}

function mib(bytes) {
  return `${(bytes / 1024 / 1024).toFixed(1)} MiB`;
}

async function sha256File(path) {
  const hash = createHash("sha256");
  await pipeline(createReadStream(path), hash);
  return hash.digest("hex");
}

function fnv1a64(bytes) {
  let hash = 0xcbf29ce484222325n;
  for (const byte of bytes) {
    hash ^= BigInt(byte);
    hash = (hash * 0x100000001b3n) & 0xffffffffffffffffn;
  }
  return `fnv1a64:${hash.toString(16).padStart(16, "0")}`;
}

function args() {
  const out = { _: [] };
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i++) {
    if (argv[i].startsWith("--")) out[argv[i].slice(2)] = argv[i + 1], i++;
    else out._.push(argv[i]);
  }
  return out;
}

function plan() {
  mkdirSync(cache, { recursive: true });
  const free = statfsSync(cache);
  const freeBytes = Number(free.bavail) * Number(free.bsize);
  console.log(`cache:        ${cache}`);
  console.log(`free space:   ${mib(freeBytes)}`);
  console.log(`archive:      ${manifest.archive.url}`);
  console.log(`              ${mib(manifest.archive.size)} (${manifest.archive.size} bytes), ` +
    (existsSync(archivePath) ? `cached (${mib(statSync(archivePath).size)})` : "not cached"));
  const cats = manifest.categories.filter((c) => c.selected);
  const extracted = cats.reduce((n, c) => n + c.extracted_bytes_estimate, 0);
  console.log(`extraction:   ${cats.map((c) => c.id).join(", ")} ≈ ${mib(extracted)}`);
  const needed = manifest.archive.size + extracted;
  console.log(`needed:       ≈ ${mib(needed)} in total (the archive can be deleted after extraction)`);
  if (needed > freeBytes) fail("not enough free space in the cache");
}

async function download(url, target, expectedSize) {
  const part = `${target}.part`;
  let have = existsSync(part) ? statSync(part).size : 0;
  if (have > expectedSize) fail(`${part} is larger than expected; delete it`);
  if (have === expectedSize) { renameSync(part, target); return; }
  const headers = have > 0 ? { Range: `bytes=${have}-` } : {};
  const response = await fetch(url, { headers });
  if (!(response.status === 200 || response.status === 206)) fail(`${url}: HTTP ${response.status}`);
  if (have > 0 && response.status === 200) have = 0; // the server ignored the range: start again
  console.log(`downloading ${url} from byte ${have}`);
  const out = createWriteStream(part, { flags: have > 0 ? "a" : "w" });
  let done = have, last = Date.now();
  const body = Readable.fromWeb(response.body);
  body.on("data", (chunk) => {
    done += chunk.length;
    if (Date.now() - last > 5000) { last = Date.now(); console.log(`  ${mib(done)} / ${mib(expectedSize)}`); }
  });
  await pipeline(body, out);
  const size = statSync(part).size;
  if (size !== expectedSize) fail(`${part}: ${size} bytes, expected ${expectedSize}; run fetch again to resume`);
  renameSync(part, target);
}

async function fetchAll() {
  plan();
  mkdirSync(visaDir, { recursive: true });
  // The split file, pinned to a commit of the authors' repository.
  if (!existsSync(splitPath)) {
    const response = await fetch(manifest.split.url);
    if (!response.ok) fail(`${manifest.split.url}: HTTP ${response.status}`);
    writeFileSync(splitPath, Buffer.from(await response.arrayBuffer()));
  }
  const splitHash = await sha256File(splitPath);
  if (splitHash !== manifest.split.sha256) fail(`${splitPath}: SHA-256 ${splitHash}, expected ${manifest.split.sha256}`);
  console.log(`split file ok (${manifest.split.name}, sha256 ${splitHash.slice(0, 16)}…)`);

  if (!existsSync(archivePath)) await download(manifest.archive.url, archivePath, manifest.archive.size);
  const size = statSync(archivePath).size;
  if (size !== manifest.archive.size) fail(`${archivePath}: ${size} bytes, expected ${manifest.archive.size}`);
  console.log("hashing the archive (SHA-256)…");
  const hash = await sha256File(archivePath);
  if (manifest.archive.sha256 && hash !== manifest.archive.sha256) {
    fail(`${archivePath}: SHA-256 ${hash}, expected ${manifest.archive.sha256}. Delete it and fetch again.`);
  }
  writeFileSync(join(visaDir, "download.json"), JSON.stringify({
    url: manifest.archive.url, size, sha256: hash, checked: new Date().toISOString(),
    matches_recorded: manifest.archive.sha256 === hash,
  }, null, 2));
  console.log(`archive ok: ${size} bytes, sha256 ${hash}`);
}

// ---- tar reading (ustar and GNU long names), selected members only ----

function field(header, start, length) {
  const raw = header.subarray(start, start + length);
  const end = raw.indexOf(0);
  return raw.subarray(0, end < 0 ? length : end).toString("utf8");
}

function octal(header, start, length) {
  const text = field(header, start, length).trim();
  return text ? parseInt(text, 8) : 0;
}

function safeTarget(name, categories) {
  // name: "<category>/Data/Images/..." with "/" separators.
  if (name.includes("\\") || name.startsWith("/") || /^[A-Za-z]:/.test(name)) return { reject: "absolute or backslash path" };
  const normal = posix.normalize(name);
  if (normal.split("/").includes("..")) return { reject: "parent reference" };
  const category = normal.split("/")[0];
  if (!categories.has(category)) return { skip: true };
  const target = resolve(extractedDir, ...normal.split("/"));
  if (!target.startsWith(resolve(extractedDir) + sep)) return { reject: "outside the extraction folder" };
  return { target };
}

async function extract(selected) {
  if (!existsSync(archivePath)) fail("no archive; run fetch first");
  const categories = new Set(selected);
  mkdirSync(extractedDir, { recursive: true });
  const fd = openSync(archivePath, "r");
  const header = Buffer.alloc(512);
  let offset = 0, longName = null;
  const counts = { written: 0, kept: 0, rejected: 0 };
  try {
    for (;;) {
      if (readSync(fd, header, 0, 512, offset) !== 512) break;
      if (header.every((b) => b === 0)) break;
      const size = octal(header, 124, 12);
      const type = String.fromCharCode(header[156] || 48);
      const dataStart = offset + 512;
      offset = dataStart + Math.ceil(size / 512) * 512;
      if (type === "L") { // GNU long name: the next header's name
        const data = Buffer.alloc(size);
        readSync(fd, data, 0, size, dataStart);
        longName = data.toString("utf8").replace(/\0+$/, "");
        continue;
      }
      const prefix = field(header, 345, 155);
      const name = longName ?? (prefix && header.subarray(257, 263).toString() === "ustar\0" ? `${prefix}/${field(header, 0, 100)}` : field(header, 0, 100));
      longName = null;
      if (type === "5") continue; // directories are created for files
      const where = safeTarget(name, categories);
      if (where.skip) continue;
      if (type !== "0" && type !== "\0") {
        if (!where.skip) { counts.rejected++; console.warn(`  rejected ${name}: entry type ${type} (not a regular file)`); }
        continue;
      }
      if (where.reject) { counts.rejected++; console.warn(`  rejected ${name}: ${where.reject}`); continue; }
      const data = Buffer.alloc(size);
      readSync(fd, data, 0, size, dataStart);
      if (existsSync(where.target)) {
        const old = readFileSync(where.target);
        if (old.equals(data)) { counts.kept++; continue; }
        fail(`${where.target} exists with other content; refusing to overwrite (delete it to extract again)`);
      }
      mkdirSync(dirname(where.target), { recursive: true });
      writeFileSync(where.target, data, { flag: "wx" });
      counts.written++;
    }
  } finally {
    closeSync(fd);
  }
  console.log(`extracted ${[...categories].join(", ")}: ${counts.written} written, ${counts.kept} already there, ${counts.rejected} rejected`);
}

// ---- deterministic subsets ----

function readSplit() {
  const lines = readFileSync(splitPath, "utf8").split(/\r?\n/).filter(Boolean);
  const [head, ...rows] = lines;
  const cols = head.split(",");
  return rows.map((line) => Object.fromEntries(line.split(",").map((v, i) => [cols[i], v])));
}

// A stable order that does not depend on file names' meaning: SHA-256 of
// "<seed>/<image path>". Selection takes the first n in that order.
function ranked(rows, seed) {
  return rows
    .map((r) => ({ r, k: createHash("sha256").update(`${seed}/${r.image}`).digest("hex") }))
    .sort((a, b) => (a.k < b.k ? -1 : a.k > b.k ? 1 : 0))
    .map((x) => x.r);
}

function sampleId(row) {
  // "pcb1/Data/Images/Anomaly/012.JPG" -> "pcb1/anomaly/012"
  const parts = row.image.split("/");
  return `${parts[0]}/${parts[3].toLowerCase()}/${parts[4].replace(/\.[^.]+$/, "")}`;
}

function writeDataset(category, profile, rows, outcomes) {
  const folder = join(extractedDir, category.id);
  const samples = rows.map((row, i) => {
    const rel = row.image.split("/").slice(1).join("/");
    const file = join(folder, ...rel.split("/"));
    if (!existsSync(file)) fail(`${file} is missing; run extract for ${category.id}`);
    const metadata = { visa_id: sampleId(row), visa_split: row.split, visa_label: row.label };
    if (row.mask) metadata.ground_truth_mask = row.mask.split("/").slice(1).join("/");
    return {
      id: `s${String(i + 1).padStart(6, "0")}`,
      path: rel,
      name: sampleId(row).replace(/\//g, "_"),
      checksum: fnv1a64(readFileSync(file)),
      expected: row.label === "normal" ? "good" : "defective",
      tags: [row.split, row.label],
      metadata,
    };
  });
  const dataset = {
    format: "openvision.dataset",
    format_version: outcomes ? 2 : 1,
    name: `VisA ${category.name} — ${profile.name}`,
    description: `${profile.description} Generated by scripts/visa.mjs from VisA (CC BY 4.0, Zou et al. 2022) with seed "${profile.seed}". 'expected' is the dataset's own normal/anomaly label; any outcome a workflow gives beyond that is an illustrative policy, not a dataset annotation.`,
    ...(outcomes ? { outcomes } : {}),
    next_id: samples.length + 1,
    samples,
  };
  const path = join(folder, `${profile.id}.ovdata.json`);
  writeFileSync(path, JSON.stringify(dataset, null, 2) + "\n");
  return { path, count: samples.length, normal: rows.filter((r) => r.label === "normal").length };
}

function subsets() {
  const split = readSplit();
  const outcomes = JSON.parse(readFileSync(join(showcase, "datasets", "outcomes.json"), "utf8"));
  const summary = {};
  for (const category of manifest.categories.filter((c) => c.selected)) {
    if (!existsSync(join(extractedDir, category.id))) { console.warn(`skipping ${category.id}: not extracted`); continue; }
    const rows = split.filter((r) => r.object === category.id);
    const train = rows.filter((r) => r.split === "train");
    const test = rows.filter((r) => r.split === "test");
    summary[category.id] = {};
    const p = Object.fromEntries(manifest.profiles.map((x) => [x.id, x]));
    // References: normal images of the official training split only.
    const references = ranked(train, p.references.seed).slice(0, p.references.normal);
    const refSet = new Set(references.map((r) => r.image));
    // Tuning: other training normals and a few test anomalies, which are
    // then removed from every evaluation profile.
    const tuning = [
      ...ranked(train.filter((r) => !refSet.has(r.image)), p.tuning.seed).slice(0, p.tuning.normal),
      ...ranked(test.filter((r) => r.label === "anomaly"), p.tuning.seed).slice(0, p.tuning.anomaly),
    ];
    const tuneSet = new Set(tuning.map((r) => r.image));
    const held = test.filter((r) => !tuneSet.has(r.image));
    for (const profile of manifest.profiles) {
      let chosen;
      if (profile.id === "references") chosen = references;
      else if (profile.id === "tuning") chosen = tuning;
      else {
        const normal = ranked(held.filter((r) => r.label === "normal"), profile.seed);
        const anomaly = ranked(held.filter((r) => r.label === "anomaly"), profile.seed);
        chosen = profile.normal === "all"
          ? [...normal, ...anomaly]
          : [...normal.slice(0, profile.normal), ...anomaly.slice(0, profile.anomaly)];
      }
      const written = writeDataset(category, profile, chosen, profile.id === "references" || profile.id === "tuning" ? null : outcomes);
      summary[category.id][profile.id] = { file: written.path, samples: written.count, normal: written.normal };
      console.log(`${category.id}/${profile.id}: ${written.count} samples (${written.normal} normal) -> ${written.path}`);
    }
  }
  writeFileSync(join(visaDir, "subsets.json"), JSON.stringify(summary, null, 2));
}

const a = args();
const command = a._[0] ?? "plan";
const selected = (a.categories ?? manifest.categories.filter((c) => c.selected).map((c) => c.id).join(",")).split(",");
for (const c of selected) if (!manifest.categories.some((m) => m.id === c)) fail(`unknown category ${c}`);

if (command === "plan") plan();
else if (command === "fetch") await fetchAll();
else if (command === "extract") await extract(selected);
else if (command === "subsets") subsets();
else if (command === "all") { await fetchAll(); await extract(selected); subsets(); }
else fail(`unknown command ${command}`);
