// Decoder for the binary image preview format produced by
// `ov_session::encode_preview` (see docs/desktop.md):
//
//   bytes 0..4    magic "OVIM"
//   u32 LE        format version (1)
//   u32 LE        preview width, preview height
//   u32 LE        source width, source height
//   then          width * height * 4 bytes of RGBA8, rows top to bottom

export const PREVIEW_HEADER_LENGTH = 24;

export interface Preview {
  width: number;
  height: number;
  /** Size of the image the preview was made from; larger if subsampled. */
  sourceWidth: number;
  sourceHeight: number;
  /** RGBA8, `width * height * 4` bytes. A view into the fetched buffer. */
  pixels: Uint8ClampedArray;
}

export function decodePreview(buffer: ArrayBuffer): Preview {
  if (buffer.byteLength < PREVIEW_HEADER_LENGTH) {
    throw new Error('image preview is truncated');
  }
  const view = new DataView(buffer);
  const magic = String.fromCharCode(view.getUint8(0), view.getUint8(1), view.getUint8(2), view.getUint8(3));
  if (magic !== 'OVIM') throw new Error('not an image preview');
  const version = view.getUint32(4, true);
  if (version !== 1) throw new Error(`unsupported image preview version ${version}`);
  const width = view.getUint32(8, true);
  const height = view.getUint32(12, true);
  const expected = PREVIEW_HEADER_LENGTH + width * height * 4;
  if (buffer.byteLength !== expected) {
    throw new Error(`image preview has ${buffer.byteLength} bytes, expected ${expected}`);
  }
  return {
    width,
    height,
    sourceWidth: view.getUint32(16, true),
    sourceHeight: view.getUint32(20, true),
    pixels: new Uint8ClampedArray(buffer, PREVIEW_HEADER_LENGTH),
  };
}

// Decoder for a region of an image (`ov_session::encode_region`):
//
//   bytes 0..4    magic "OVRG"
//   u32 LE        format version (1)
//   u32 LE        x, y, width, height: the source pixels covered
//   u32 LE        level: each output pixel averages a 2^level square
//   u32 LE        output width, output height
//   u32 LE        channels (1 gray, 3 RGB, 4 RGBA)
//   u32 LE        source width, source height
//   then          out_width * out_height * channels bytes, rows top to bottom

export const REGION_HEADER_LENGTH = 48;

export interface RegionRequest {
  x: number;
  y: number;
  width: number;
  height: number;
  level: number;
}

export interface Region extends RegionRequest {
  outWidth: number;
  outHeight: number;
  channels: 1 | 3 | 4;
  sourceWidth: number;
  sourceHeight: number;
  /** The pixel bytes in their own channels. A view into the fetched buffer. */
  data: Uint8Array;
}

export function decodeRegion(buffer: ArrayBuffer): Region {
  if (buffer.byteLength < REGION_HEADER_LENGTH) throw new Error('image region is truncated');
  const view = new DataView(buffer);
  const magic = String.fromCharCode(view.getUint8(0), view.getUint8(1), view.getUint8(2), view.getUint8(3));
  if (magic !== 'OVRG') throw new Error('not an image region');
  const field = (index: number) => view.getUint32(4 + index * 4, true);
  if (field(0) !== 1) throw new Error(`unsupported image region version ${field(0)}`);
  const channels = field(8);
  if (channels !== 1 && channels !== 3 && channels !== 4) throw new Error(`unsupported channel count ${channels}`);
  const region: Omit<Region, 'data'> = {
    x: field(1),
    y: field(2),
    width: field(3),
    height: field(4),
    level: field(5),
    outWidth: field(6),
    outHeight: field(7),
    channels,
    sourceWidth: field(9),
    sourceHeight: field(10),
  };
  const expected = REGION_HEADER_LENGTH + region.outWidth * region.outHeight * channels;
  if (buffer.byteLength !== expected) throw new Error(`image region has ${buffer.byteLength} bytes, expected ${expected}`);
  return { ...region, data: new Uint8Array(buffer, REGION_HEADER_LENGTH) };
}

/** The region's pixels as RGBA8 for drawing (gray becomes R=G=B, opaque). */
export function regionToRgba(region: Region): Uint8ClampedArray {
  const count = region.outWidth * region.outHeight;
  const out = new Uint8ClampedArray(count * 4);
  const { data, channels } = region;
  for (let i = 0; i < count; i++) {
    const o = i * 4;
    if (channels === 1) {
      const v = data[i] ?? 0;
      out[o] = v;
      out[o + 1] = v;
      out[o + 2] = v;
      out[o + 3] = 255;
    } else {
      const s = i * channels;
      out[o] = data[s] ?? 0;
      out[o + 1] = data[s + 1] ?? 0;
      out[o + 2] = data[s + 2] ?? 0;
      out[o + 3] = channels === 4 ? (data[s + 3] ?? 0) : 255;
    }
  }
  return out;
}

/** The values of output pixel (column, row) in the region's own channels. */
export function regionPixel(region: Region, column: number, row: number): number[] | null {
  if (column < 0 || row < 0 || column >= region.outWidth || row >= region.outHeight) return null;
  const start = (row * region.outWidth + column) * region.channels;
  return Array.from(region.data.subarray(start, start + region.channels));
}

/** Encodes a region the way the backend does; for tests and fakes. */
export function encodeRegion(region: Omit<Region, 'data'>, data: Uint8Array): ArrayBuffer {
  const buffer = new ArrayBuffer(REGION_HEADER_LENGTH + data.length);
  const view = new DataView(buffer);
  'OVRG'.split('').forEach((c, i) => view.setUint8(i, c.charCodeAt(0)));
  [
    1,
    region.x,
    region.y,
    region.width,
    region.height,
    region.level,
    region.outWidth,
    region.outHeight,
    region.channels,
    region.sourceWidth,
    region.sourceHeight,
  ].forEach((value, i) => view.setUint32(4 + i * 4, value, true));
  new Uint8Array(buffer, REGION_HEADER_LENGTH).set(data);
  return buffer;
}
