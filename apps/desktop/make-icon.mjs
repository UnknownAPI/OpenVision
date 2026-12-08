// Generates the application icon source (a 1024x1024 PNG) without any
// image tooling: `node make-icon.mjs && pnpm tauri icon app-icon.png`.
import { writeFileSync } from 'node:fs';
import { crc32, deflateSync } from 'node:zlib';

const size = 1024;
const raw = Buffer.alloc((size * 4 + 1) * size);
const centre = size / 2;
for (let y = 0; y < size; y++) {
  const row = y * (size * 4 + 1);
  raw[row] = 0;
  for (let x = 0; x < size; x++) {
    const d = Math.hypot(x - centre, y - centre);
    let [r, g, b] = [24, 24, 27];
    if (d > 250 && d < 330) [r, g, b] = [56, 189, 248];
    else if (d < 120) [r, g, b] = [244, 244, 245];
    const inside = Math.abs(x - centre) < 470 && Math.abs(y - centre) < 470;
    raw.set([r, g, b, inside ? 255 : 0], row + 1 + x * 4);
  }
}
const chunk = (type, data) => {
  const body = Buffer.concat([Buffer.from(type), data]);
  const out = Buffer.alloc(body.length + 8);
  out.writeUInt32BE(data.length, 0);
  body.copy(out, 4);
  out.writeUInt32BE(crc32(body), body.length + 4);
  return out;
};
const header = Buffer.alloc(13);
header.writeUInt32BE(size, 0);
header.writeUInt32BE(size, 4);
header.set([8, 6, 0, 0, 0], 8);
writeFileSync(
  'app-icon.png',
  Buffer.concat([
    Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
    chunk('IHDR', header),
    chunk('IDAT', deflateSync(raw)),
    chunk('IEND', Buffer.alloc(0)),
  ]),
);
