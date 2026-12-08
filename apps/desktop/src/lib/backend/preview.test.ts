import { describe, expect, it } from 'vitest';
import { fixtures } from '../../test/fake-backend';
import { toBackendError } from './api';
import { decodePreview, PREVIEW_HEADER_LENGTH } from './preview';

function bytes(hex: string): ArrayBuffer {
  const clean = hex.replace(/\s+/g, '');
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  return out.buffer;
}

// The same bytes are asserted on the Rust side
// (crates/ov-cli/tests/frontend_fixtures.rs): a 2×1 gray image [7, 200].
const GOLDEN = '4f56494d 01000000 02000000 01000000 02000000 01000000 070707ff c8c8c8ff';

describe('decodePreview', () => {
  it('decodes the documented byte layout', () => {
    const preview = decodePreview(bytes(GOLDEN));
    expect(preview.width).toBe(2);
    expect(preview.height).toBe(1);
    expect(preview.sourceWidth).toBe(2);
    expect(preview.sourceHeight).toBe(1);
    expect([...preview.pixels]).toEqual([7, 7, 7, 255, 200, 200, 200, 255]);
  });

  it('views the pixels in place instead of copying them', () => {
    const buffer = bytes(GOLDEN);
    const preview = decodePreview(buffer);
    expect(preview.pixels.buffer).toBe(buffer);
    expect(preview.pixels.byteOffset).toBe(PREVIEW_HEADER_LENGTH);
  });

  it('decodes a preview produced by the real backend', () => {
    const preview = decodePreview(fixtures.previewBytes());
    expect([preview.width, preview.height]).toEqual([4, 4]);
    expect(preview.pixels.length).toBe(4 * 4 * 4);
    // Every pixel of an encoded preview is opaque RGBA.
    for (let i = 3; i < preview.pixels.length; i += 4) expect(preview.pixels[i]).toBe(255);
  });

  it('reports the source size of a subsampled preview', () => {
    const preview = decodePreview(bytes('4f56494d 01000000 01000000 01000000 00200000 00100000 01020304'));
    expect([preview.width, preview.height]).toEqual([1, 1]);
    expect([preview.sourceWidth, preview.sourceHeight]).toEqual([8192, 4096]);
  });

  it('rejects data that is not a preview', () => {
    expect(() => decodePreview(bytes('4f56494d'))).toThrow(/truncated/);
    expect(() => decodePreview(bytes(GOLDEN.replace('4f56494d', '89504e47')))).toThrow(/not an image preview/);
    expect(() => decodePreview(bytes(GOLDEN.replace('01000000', '02000000')))).toThrow(/version 2/);
    expect(() => decodePreview(bytes(GOLDEN + 'ff'))).toThrow(/expected 32/);
    expect(() => decodePreview(bytes(GOLDEN.slice(0, -2)))).toThrow(/expected 32/);
  });
});

describe('toBackendError', () => {
  it('keeps the structure of a backend error', () => {
    const error = toBackendError({
      kind: 'invalid_workflow',
      message: 'the workflow has errors and cannot run',
      diagnostics: [{ severity: 'error', code: 'missing-input', message: 'm', location: { node: 'a', port: 'b', interface: null } }],
    });
    expect(error.kind).toBe('invalid_workflow');
    expect(error.message).toBe('the workflow has errors and cannot run');
    expect(error.diagnostics).toHaveLength(1);
  });

  it('wraps anything else as an internal error', () => {
    expect(toBackendError(new Error('boom')).kind).toBe('internal');
    expect(toBackendError('text').message).toBe('text');
    expect(toBackendError({ kind: 'edit', message: 'x' }).diagnostics).toEqual([]);
  });
});
