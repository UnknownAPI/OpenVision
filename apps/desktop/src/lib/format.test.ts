import { describe, expect, it } from 'vitest';
import { fileName, formatDuration, frameText, formatLiteral, formatValue, isLiteralType, parseLiteral, shortType, typeColor } from './format';
import { centered, fit, pinched, samplePixel, toImage, turned, wheelFactor, zoomAt, FIT_SCALE, MAX_SCALE, ZOOM_STEP } from './viewer/transform';

describe('parseLiteral', () => {
  it('parses integers strictly', () => {
    expect(parseLiteral('200', 'core.int')).toBe(200);
    expect(parseLiteral('-3', 'core.int')).toBe(-3);
    expect(parseLiteral('1.5', 'core.int')).toBeUndefined();
    expect(parseLiteral('abc', 'core.int')).toBeUndefined();
    expect(parseLiteral('', 'core.int')).toBeUndefined();
    expect(parseLiteral('99999999999999999999', 'core.int')).toBeUndefined();
  });

  it('parses floats and rejects non-numbers', () => {
    expect(parseLiteral('0.25', 'core.float')).toBe(0.25);
    expect(parseLiteral('1e-3', 'core.float')).toBe(0.001);
    expect(parseLiteral('', 'core.float')).toBeUndefined();
    expect(parseLiteral('NaN', 'core.float')).toBeUndefined();
    expect(parseLiteral('Infinity', 'core.float')).toBeUndefined();
  });

  it('parses booleans and keeps strings verbatim', () => {
    expect(parseLiteral('true', 'core.bool')).toBe(true);
    expect(parseLiteral('yes', 'core.bool')).toBeUndefined();
    expect(parseLiteral(' a b ', 'core.string')).toBe(' a b ');
  });

  it('cannot produce a value of a type without a literal form', () => {
    expect(parseLiteral('x', 'core.image')).toBeUndefined();
    expect(isLiteralType('core.image')).toBe(false);
    expect(isLiteralType('core.int')).toBe(true);
  });
});

describe('formatting', () => {
  it('chooses a duration unit by magnitude', () => {
    expect(formatDuration(500)).toBe('500 ns');
    expect(formatDuration(10_400)).toBe('10.4 µs');
    expect(formatDuration(1_090_000)).toBe('1.09 ms');
    expect(formatDuration(2_500_000_000)).toBe('2.50 s');
  });

  it('formats literals and run-time values', () => {
    expect(formatLiteral('a')).toBe('"a"');
    expect(formatLiteral(false)).toBe('false');
    expect(formatLiteral({ center: { x: 3.25, y: 3 }, radius: 2, frame: null })).toBe('center (x 3.25, y 3), radius 2');
    expect(formatValue(0.6875)).toBe('0.6875');
    expect(
      formatValue({ type: 'core.tensor', element: 'f32', shape: [1, 3, 2, 2], bytes: 48, preview: [0.5, null, 2] }),
    ).toBe('tensor f32 [1, 3, 2, 2] [0.5, NaN, 2, …]');
    expect(formatValue({ type: 'core.tensor', element: 'u8', shape: [2], bytes: 2, device: 'cuda:0', preview: [] })).toBe(
      'tensor u8 [2] on cuda:0',
    );
    expect(formatValue(1 / 3)).toBe('0.33333333');
    expect(formatValue({ type: 'core.image', width: 4, height: 4, format: 'gray8', frame: 'image', origin_x: 0, origin_y: 0 })).toBe(
      'image 4×4 gray8 in image',
    );
    expect(formatValue({ type: 'core.image', width: 4, height: 4, format: 'gray8', frame: 'camera', origin_x: 25, origin_y: 20 })).toBe(
      'image 4×4 gray8 in camera at (25, 20)',
    );
    expect(formatValue({ type: 'vendor.blob', display: 'blob#1', fields: [] })).toBe('blob#1');
    expect(formatValue(null)).toBe('—');
    expect(formatValue({ kind: 'quantity', type: 'std.length', value: 2.5, unit: 'mm', symbol: 'mm' })).toBe('2.5 mm');
  });

  it('derives names and colours from identifiers', () => {
    expect(shortType('core.float')).toBe('float');
    expect(shortType('plain')).toBe('plain');
    expect(typeColor('vendor.new_type')).toBe(typeColor('vendor.new_type'));
    expect(typeColor('core.image')).not.toBe(typeColor('core.float'));
    expect(fileName('C:\\work\\a.ovflow.json')).toBe('a.ovflow.json');
    expect(fileName('/work/a.ovflow.json')).toBe('a.ovflow.json');
    expect(fileName(null)).toBe('Untitled');
  });
});

describe('image viewer geometry', () => {
  const container = { width: 200, height: 100 };
  const image = { width: 40, height: 40 };

  it('fits the whole image, centred', () => {
    const view = fit(container, image, 10);
    expect(view.scale).toBe(2);
    expect(view.x).toBe(60);
    expect(view.y).toBe(10);
  });

  it('limits magnification of tiny images', () => {
    expect(fit({ width: 4000, height: 4000 }, { width: 1, height: 1 }).scale).toBe(FIT_SCALE);
    // A look closer than the whole of it is always possible.
    expect(MAX_SCALE).toBeGreaterThan(FIT_SCALE);
  });

  it('zooms by one step a notch, whatever the scale of the display', () => {
    for (const ratio of [1, 1.25, 1.5, 2, 2.5]) expect(wheelFactor({ deltaY: -100 / ratio }, ratio)).toBeCloseTo(ZOOM_STEP, 9);
    expect(wheelFactor({ deltaY: -100 }, 2)).toBeCloseTo(ZOOM_STEP, 9);
    expect(turned({ deltaY: -7 }, 2)).toBe(-7);
    expect(pinched({ deltaY: -7, ctrlKey: true }, 2)).toBe(true);
    expect(pinched({ deltaY: -40, ctrlKey: true }, 2.5)).toBe(false);
  });

  it('centres at a given scale', () => {
    expect(centered(container, image, 1)).toEqual({ scale: 1, x: 80, y: 30 });
  });

  it('centres on whole device pixels in a container of odd size', () => {
    // 299 - 4000 = -3701: half of it would be -1850.5.
    expect(centered({ width: 300, height: 299 }, { width: 6000, height: 4000 }, 1, 1).y).toBe(-1850);
    // Without a ratio the image is centred exactly (as `fit` does).
    expect(centered({ width: 300, height: 299 }, { width: 6000, height: 4000 }, 1).y).toBe(-1850.5);
    // At two device pixels per CSS pixel, half a CSS pixel is a whole device pixel.
    expect(centered({ width: 300, height: 299 }, { width: 6000, height: 4000 }, 0.5, 2).y).toBe(-850.5);
    expect(centered({ width: 300, height: 299.25 }, { width: 6000, height: 4000 }, 0.5, 2).y).toBe(-850.5);
  });

  it('keeps the point under the cursor fixed while zooming', () => {
    const before = fit(container, image, 10);
    const cursor = { x: 90, y: 40 };
    const pixelBefore = { x: (cursor.x - before.x) / before.scale, y: (cursor.y - before.y) / before.scale };
    const after = zoomAt(before, cursor.x, cursor.y, 1.5);
    expect(after.scale).toBe(3);
    expect((cursor.x - after.x) / after.scale).toBeCloseTo(pixelBefore.x);
    expect((cursor.y - after.y) / after.scale).toBeCloseTo(pixelBefore.y);
  });

  it('maps screen points to pixels and rejects points outside', () => {
    const view = { scale: 2, x: 60, y: 10 };
    expect(toImage(view, image, 60, 10)).toEqual({ x: 0, y: 0 });
    expect(toImage(view, image, 139.9, 89.9)).toEqual({ x: 39, y: 39 });
    expect(toImage(view, image, 59, 10)).toBeNull();
    expect(toImage(view, image, 140, 10)).toBeNull();
  });

  it('samples pixels and reports source coordinates of subsampled previews', () => {
    const preview = {
      width: 2,
      height: 1,
      sourceWidth: 8,
      sourceHeight: 4,
      pixels: new Uint8ClampedArray([1, 2, 3, 255, 9, 8, 7, 255]),
    };
    expect(samplePixel(preview, 1, 0)).toEqual({ x: 4, y: 0, rgba: [9, 8, 7, 255] });
    expect(samplePixel(preview, 2, 0)).toBeNull();
  });
});

describe('frameText', () => {
  it('separates the frame from its origin (showcase D5)', () => {
    expect(frameText({ frame: 'board', origin_x: 0, origin_y: 0 })).toBe('frame board');
    expect(frameText({ frame: 'board', origin_x: -500, origin_y: -380 })).toBe('frame board at (-500, -380)');
  });
});
