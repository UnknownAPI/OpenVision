// Writes the reference images of the multi-component example (8-bit PGM).
// Deterministic: run `node generate.mjs` in this folder to recreate them.
// Each component is a 60 × 30 px plate (gray 200) with a hole of radius 7
// at its centre, on a dark background (30). The ground truth is listed in
// README.md and checked by multi_component.ovtest.json.
import { writeFileSync } from 'node:fs';

const W = 360, H = 140, BG = 30, PLATE = 200;

function scene(components, specks = []) {
  const px = new Uint8Array(W * H).fill(BG);
  for (const c of components) {
    const { x, y, angle = 0, length = 60, width = 30, hole = 0, dirt = false } = c;
    const t = (angle * Math.PI) / 180, cos = Math.cos(t), sin = Math.sin(t);
    for (let j = 0; j < H; j++) {
      for (let i = 0; i < W; i++) {
        const dx = i + 0.5 - x, dy = j + 0.5 - y;
        const u = dx * cos + dy * sin, v = -dx * sin + dy * cos;
        if (Math.abs(u) > length / 2 || Math.abs(v) > width / 2) continue;
        let value = PLATE;
        if (hole !== null && Math.hypot(u - hole, v) < 7) value = BG;
        if (dirt && Math.abs(u + 18) < 1.6 && Math.abs(v) < 1.6) value = BG;
        px[j * W + i] = value;
      }
    }
  }
  for (const [x, y] of specks) {
    for (let j = y; j < y + 2; j++) for (let i = x; i < x + 2; i++) px[j * W + i] = PLATE;
  }
  return px;
}

function write(name, px) {
  const header = Buffer.from(`P5\n${W} ${H}\n255\n`, 'ascii');
  writeFileSync(name, Buffer.concat([header, Buffer.from(px)]));
}

// Four good components, two of them rotated, and two specks of debris on
// the background (too small to be components).
write('nominal.pgm', scene(
  [{ x: 50, y: 70 }, { x: 130, y: 60, angle: 20 }, { x: 215, y: 75, angle: -35 }, { x: 300, y: 70, angle: 90 }],
  [[10, 10], [180, 125]],
));
// Good; no hole (bad); dirt on the surface (to clean); cut off by the
// right edge of the image (unknown: it cannot be judged whole).
write('defects.pgm', scene([
  { x: 50, y: 70, angle: 10 },
  { x: 130, y: 70, hole: null },
  { x: 215, y: 70, angle: -15, dirt: true },
  { x: 345, y: 70 },
]));
// Too long (76 px: bad); hole 15 px off centre (bad); two good ones.
write('sizes.pgm', scene([
  { x: 55, y: 70, length: 76 },
  { x: 140, y: 70, angle: 30, hole: 15 },
  { x: 220, y: 70 },
  { x: 300, y: 65, angle: -60 },
]));
// No component at all.
write('empty.pgm', scene([], [[100, 50]]));
