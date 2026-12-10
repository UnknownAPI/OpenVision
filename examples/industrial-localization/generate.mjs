// Writes the images of the industrial-localization example (8-bit PGM).
// Deterministic: run `node generate.mjs` in this folder to recreate them.
//
// The part is an L-shaped bracket (gray 215) with a hole (gray 35) on a
// textured background. In the bracket's own frame (origin at the middle of
// its bar, x along the bar, y towards the leg; pixels):
//   bar   |x| <= 32, |y| <= 7
//   leg   -32 <= x <= -20, 7 < y <= 28
//   hole  centre (16, 0), radius 4.5
// Each image places the bracket at a known pose (origin position and
// angle). The poses are the ground truth, listed in README.md and checked
// by industrial_localization.ovtest.json; the workflow never sees them.
import { writeFileSync } from 'node:fs';

const BAR = 215, HOLE = 35;

function background(x, y) {
  return 92 + 16 * Math.sin(x / 11) * Math.cos(y / 13) + 6 * Math.sin((x + 2 * y) / 3.7);
}

function bracket(u, v, hole) {
  if (hole && Math.hypot(u - 16, v) <= 4.5) return HOLE;
  if (Math.abs(u) <= 32 && Math.abs(v) <= 7) return BAR;
  if (u >= -32 && u <= -20 && v > 7 && v <= 28) return BAR;
  return null;
}

/** Distractors: bars and discs that are not brackets. */
function clutter(x, y) {
  if (Math.abs(x - 70) <= 30 && Math.abs(y - 60) <= 6) return 200;
  if (Math.hypot(x - 330, y - 240) <= 14) return 205;
  if (Math.abs(x - 90) <= 6 && Math.abs(y - 230) <= 28) return 210;
  return null;
}

function render(width, height, parts, withClutter = false) {
  const px = new Uint8Array(width * height);
  const samples = [0.25, 0.75];
  for (let j = 0; j < height; j++) {
    for (let i = 0; i < width; i++) {
      let sum = 0;
      for (const sy of samples) {
        for (const sx of samples) {
          const x = i + sx, y = j + sy;
          let value = background(x, y);
          if (withClutter) value = clutter(x, y) ?? value;
          for (const p of parts) {
            const t = (p.angle * Math.PI) / 180, c = Math.cos(t), s = Math.sin(t);
            const dx = x - p.x, dy = y - p.y;
            const u = c * dx + s * dy, v = -s * dx + c * dy;
            value = bracket(u, v, p.hole !== false) ?? value;
          }
          sum += value;
        }
      }
      px[j * width + i] = Math.max(0, Math.min(255, Math.round(sum / 4)));
    }
  }
  return px;
}

function write(name, width, height, px) {
  const header = Buffer.from(`P5\n${width} ${height}\n255\n`, 'ascii');
  writeFileSync(name, Buffer.concat([header, Buffer.from(px)]));
}

// The reference the pattern is trained on: the bracket at 0° with its
// origin at (120, 100).
write('reference.pgm', 260, 220, render(260, 220, [{ x: 120, y: 100, angle: 0 }]));

const W = 400, H = 300;
const cases = {
  'nominal.pgm': [{ x: 210.0, y: 150.0, angle: 0 }],
  'shifted.pgm': [{ x: 143.4, y: 187.7, angle: 0 }],
  'rotated.pgm': [{ x: 241.6, y: 132.3, angle: 33 }],
  'rotated_far.pgm': [{ x: 168.2, y: 158.9, angle: -71 }],
  'no_hole.pgm': [{ x: 205.5, y: 151.2, angle: 15, hole: false }],
  'clutter.pgm': [{ x: 262.8, y: 118.4, angle: -20 }],
  'empty.pgm': [],
  'two_brackets.pgm': [
    { x: 120.0, y: 110.0, angle: 0 },
    { x: 280.5, y: 190.2, angle: 25 },
  ],
};
for (const [name, parts] of Object.entries(cases)) {
  write(name, W, H, render(W, H, parts, name === 'clutter.pgm'));
  console.log(name, JSON.stringify(parts));
}
