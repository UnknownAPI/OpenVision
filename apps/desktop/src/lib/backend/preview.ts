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
