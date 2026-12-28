import { isBlobs, isImg, type Img, type Value } from './engine';

/** Draws a value into a canvas of any size: an image as it is, shapes over the picture they were found in. */
export function paint(canvas: HTMLCanvasElement, value: Value | undefined, backdrop: Img | undefined) {
  const ctx = canvas.getContext('2d');
  if (!ctx) return;
  const { width: cw, height: ch } = canvas;
  const shapes = isBlobs(value);
  const img = isImg(value) ? value : shapes ? backdrop : undefined;
  if (!img || cw === 0 || ch === 0) { ctx.clearRect(0, 0, cw, ch); return; }
  const out = ctx.createImageData(cw, ch);
  const px = new Uint32Array(out.data.buffer);
  for (let y = 0; y < ch; y++) {
    const row = Math.min(img.h - 1, ((y + 0.5) * img.h / ch) | 0) * img.w;
    for (let x = 0; x < cw; x++) {
      let v = img.data[row + Math.min(img.w - 1, ((x + 0.5) * img.w / cw) | 0)]!;
      if (shapes) v = (v * 0.55) | 0;
      px[y * cw + x] = 0xff000000 | (v << 16) | (v << 8) | v;
    }
  }
  ctx.putImageData(out, 0, 0);
  if (!shapes) return;
  ctx.strokeStyle = getComputedStyle(canvas).getPropertyValue('--mark').trim() || '#6cf';
  ctx.lineWidth = Math.max(1.5, cw / 180);
  const [sx, sy] = [cw / img.w, ch / img.h];
  for (const b of value) ctx.strokeRect(b.x0 * sx - 2, b.y0 * sy - 2, (b.x1 - b.x0 + 1) * sx + 4, (b.y1 - b.y0 + 1) * sy + 4);
}
