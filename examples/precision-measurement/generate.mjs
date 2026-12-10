// Writes the images of the precision-measurement example (8-bit PGM).
// Deterministic: run `node generate.mjs` in this folder to recreate them.
//
// The part is a machined plate (gray 200) on a dark, slightly textured
// background (about 50). In the plate's own frame (origin at its centre, x
// along its length; pixels):
//   plate  |x| <= W / 2, |y| <= H / 2
//   hole   centre (55, 0), diameter D (dark, 40)
//   slot   |x + 60| <= S / 2, |y| <= 30 (dark, 40)
// Each image places the plate at a known pose with known dimensions; they
// are the ground truth, listed in README.md and checked by
// precision_measurement.ovtest.json. The workflow never sees them.
// Every pixel integrates the scene over 8 × 8 samples.
import { writeFileSync } from 'node:fs';

const PLATE = 200, CUT = 40;

function background(x, y) {
  return 50 + 6 * Math.sin(x / 9) * Math.cos(y / 11);
}

function scene(x, y, p) {
  if (!p) return background(x, y);
  const t = (p.angle * Math.PI) / 180, c = Math.cos(t), s = Math.sin(t);
  const dx = x - p.x, dy = y - p.y;
  const u = c * dx + s * dy, v = -s * dx + c * dy;
  // A burr: a bump on the plate's upper edge (y = -H/2), 20 px wide and
  // 5 px high, under most of one caliper.
  const burr = p.burr && Math.abs(u - p.burr) <= 10 && v < -p.h / 2 && v >= -p.h / 2 - 5;
  if (!burr && (Math.abs(u) > p.w / 2 || Math.abs(v) > p.h / 2)) return background(x, y);
  if (Math.hypot(u - 55, v) <= p.d / 2) return CUT;
  if (Math.abs(u + 60) <= p.s / 2 && Math.abs(v) <= 30) return CUT;
  return PLATE;
}

/** A deterministic Gaussian-ish noise (sum of four uniforms, LCG). */
function noise(seed) {
  let state = seed >>> 0;
  const uniform = () => {
    state = (Math.imul(state, 1664525) + 1013904223) >>> 0;
    return state / 4294967296 - 0.5;
  };
  return (sigma) => sigma * Math.sqrt(3) * (uniform() + uniform() + uniform() + uniform());
}

function render(width, height, p, sigma = 0) {
  const px = new Uint8Array(width * height);
  const n = noise(7);
  for (let j = 0; j < height; j++) {
    for (let i = 0; i < width; i++) {
      let sum = 0;
      for (let sy = 0; sy < 8; sy++) {
        for (let sx = 0; sx < 8; sx++) {
          sum += scene(i + (sx + 0.5) / 8, j + (sy + 0.5) / 8, p);
        }
      }
      px[j * width + i] = Math.max(0, Math.min(255, Math.round(sum / 64 + n(sigma))));
    }
  }
  return px;
}

function write(name, width, height, px) {
  const header = Buffer.from(`P5\n${width} ${height}\n255\n`, 'ascii');
  writeFileSync(name, Buffer.concat([header, Buffer.from(px)]));
}

const W = 400, H = 300;
const nominal = { w: 220, h: 140, d: 40, s: 16 };
const cases = {
  'nominal.pgm': [{ x: 200, y: 150, angle: 0, ...nominal }],
  'moved.pgm': [{ x: 203.4, y: 147.2, angle: 1.3, ...nominal }],
  'wide_slot.pgm': [{ x: 198.6, y: 151.5, angle: -0.8, ...nominal, s: 17 }],
  'small_hole.pgm': [{ x: 201.2, y: 149.3, angle: 0.6, ...nominal, d: 39 }],
  'long_plate.pgm': [{ x: 200.5, y: 150.5, angle: 0, ...nominal, w: 221.2 }],
  'burr.pgm': [{ x: 199.3, y: 150.8, angle: -1.1, ...nominal, burr: -14 }],
  'noisy.pgm': [{ x: 201.7, y: 148.6, angle: 0.9, ...nominal }, 4],
  'empty.pgm': [null],
};
for (const [name, [p, sigma]] of Object.entries(cases)) {
  write(name, W, H, render(W, H, p, sigma ?? 0));
}
