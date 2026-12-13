#!/usr/bin/env node
// Writes the plans of the physical studies in docs/physical-validation-protocol.md
// as tables to fill in. They hold an order of work and no readings: nothing
// here was measured.
//
//   node scripts/physical-study.mjs [seed]
//
// The order is random, and the same for the same seed. `measured`, `reference`
// and their uncertainties stay empty until somebody has measured.
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { here } from './common.mjs';

const seed = Number(process.argv[2] ?? 8);
const folder = join(here, 'physical-studies');
mkdirSync(folder, { recursive: true });
const several = (n) => Array.from({ length: n }, (_, i) => i + 1);
const parts = several(10).map((n) => `part-${String(n).padStart(2, '0')}`);

function random(a) {
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
function shuffled(rows) {
  const next = random(seed);
  for (let i = rows.length - 1; i > 0; i--) {
    const j = Math.floor(next() * (i + 1));
    [rows[i], rows[j]] = [rows[j], rows[i]];
  }
  return rows;
}
const EMPTY = ['time', 'temperature', 'measured', 'uncertainty', 'reference', 'reference_uncertainty', 'decision', 'failed'];
function plan(name, rows) {
  const columns = [...Object.keys(rows[0]), ...EMPTY];
  const lines = rows.map((r) => columns.map((c) => r[c] ?? '').join(','));
  writeFileSync(join(folder, `${name}.csv`), `${columns.join(',')}\n${lines.join('\n')}\n`);
  console.log(`${name}: ${rows.length} readings planned`);
}

const places = ['centre', 'upper-left', 'upper-right', 'lower-left', 'lower-right'];
plan('accuracy', shuffled(parts.flatMap((part) => places.flatMap((place) => [0, 90, 180, 270].map((angle) => ({ part, place, angle }))))).map((r) => ({ part: r.part, trial: 1, place: r.place, angle: r.angle })));
plan('gauge', several(3).flatMap((trial) => shuffled(parts.flatMap((part) => ['A', 'B', 'C'].map((operator) => ({ part, operator, trial }))))));
plan('height', shuffled(parts.slice(0, 5).flatMap((part) => ['0 mm', '5 mm', '10 mm'].flatMap((height) => several(3).map((trial) => ({ part, trial, height }))))));
plan('stability', several(20).flatMap((day) => several(3).map((trial) => ({ part: parts[0], trial, day }))));
