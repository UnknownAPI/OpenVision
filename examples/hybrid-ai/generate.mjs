// Writes the images of the hybrid AI examples (8-bit PGM, 256 × 256).
// Deterministic: run `node generate.mjs` in this folder to recreate them.
// Each part is a 72 × 40 px plate (gray 200) with a hole of radius 8 at
// its centre, on a dark background (30). The ground truth of every image
// is written here and checked by the test suites, which never take it
// from the implementation.
import { writeFileSync } from 'node:fs';

const W = 256, H = 256, BG = 30, PLATE = 200;

function scene(parts) {
  const px = new Uint8Array(W * H).fill(BG);
  for (const p of parts) {
    const { x, y, angle = 0, length = 72, width = 40, hole = 0, holeRadius = 8 } = p;
    const t = (angle * Math.PI) / 180, cos = Math.cos(t), sin = Math.sin(t);
    // 4 × 4 supersampling: edges are partial gray values, as a camera gives.
    for (let j = 0; j < H; j++) {
      for (let i = 0; i < W; i++) {
        let sum = 0;
        for (let sj = 0; sj < 4; sj++) {
          for (let si = 0; si < 4; si++) {
            const dx = i + (si + 0.5) / 4 - x, dy = j + (sj + 0.5) / 4 - y;
            const u = dx * cos + dy * sin, v = -dx * sin + dy * cos;
            let value = BG;
            if (Math.abs(u) <= length / 2 && Math.abs(v) <= width / 2) {
              value = hole !== null && Math.hypot(u - hole, v) < holeRadius ? BG : PLATE;
            }
            sum += value;
          }
        }
        const value = Math.round(sum / 16);
        if (value !== BG) px[j * W + i] = value;
      }
    }
  }
  return px;
}

function write(name, px) {
  const header = Buffer.from(`P5\n${W} ${H}\n255\n`, 'ascii');
  writeFileSync(name, Buffer.concat([header, Buffer.from(px)]));
}

// Four good plates, three of them turned a little, none on the detector's grid.
write('nominal.pgm', scene([
  { x: 70, y: 66 },
  { x: 186, y: 62, angle: 8 },
  { x: 64, y: 190, angle: -12 },
  { x: 190, y: 186, angle: 4 },
]));
// Too long (84 px), no hole, hole 6 px off centre, good.
write('defects.pgm', scene([
  { x: 70, y: 66, length: 84 },
  { x: 186, y: 62, angle: 8, hole: null },
  { x: 64, y: 190, angle: -12, hole: 6 },
  { x: 190, y: 186, angle: 4 },
]));
// Three plates: the one at the bottom left is missing.
write('missing.pgm', scene([
  { x: 70, y: 66 },
  { x: 186, y: 62, angle: 8 },
  { x: 190, y: 186, angle: 4 },
]));
// The bottom-left plate stands on its side (turned 90°): it is found but
// does not have the expected geometry.
write('turned.pgm', scene([
  { x: 70, y: 66 },
  { x: 186, y: 62, angle: 8 },
  { x: 64, y: 186, angle: 90 },
  { x: 190, y: 186, angle: 4 },
]));
// Nothing on the carrier: the detector finds nothing.
write('empty.pgm', scene([]));

// Segmentation and defect measurement (segment_and_measure): 128 × 128,
// plates of 40 × 24 px (gray 220) on a dark background (30), axis-aligned on
// even coordinates (the segmenter decides per 2 × 2 cell), dark defects (30).
const S = 128;
function plates(rects, darks = []) {
  const px = new Uint8Array(S * S).fill(BG);
  const fill = ([x0, y0, x1, y1], value) => {
    for (let j = y0; j < y1; j++) for (let i = x0; i < x1; i++) px[j * S + i] = value;
  };
  for (const r of rects) fill(r, 220);
  for (const d of darks) fill(d, BG);
  return px;
}
function writeSmall(name, px) {
  const header = Buffer.from(`P5\n${S} ${S}\n255\n`, 'ascii');
  writeFileSync(name, Buffer.concat([header, Buffer.from(px)]));
}
const A = [16, 20, 56, 44], B = [70, 70, 110, 94];
// Two good plates.
writeSmall('seg_good.pgm', plates([A, B]));
// One defect of 6 × 6 px in the first plate.
writeSmall('seg_defect.pgm', plates([A, B], [[30, 28, 36, 34]]));
// Three defects: 6 × 6 and 4 × 4 in the first plate, 8 × 8 in the second.
writeSmall('seg_defects.pgm', plates([A, B], [[24, 28, 30, 34], [44, 36, 48, 40], [84, 78, 92, 86]]));
// A 2 × 2 px speck (one cell of the segmenter): too small to be a defect.
writeSmall('seg_speck.pgm', plates([A, B], [[32, 32, 34, 34]]));
// A bright 6 × 6 px region on the background: not a plate, unexpected.
writeSmall('seg_debris.pgm', plates([A, B, [100, 20, 106, 26]]));
// Two plates touching end to end: one region of 80 × 24 px.
writeSmall('seg_touching.pgm', plates([A, [56, 20, 96, 44]]));
// The second plate is missing.
writeSmall('seg_missing.pgm', plates([A]));
