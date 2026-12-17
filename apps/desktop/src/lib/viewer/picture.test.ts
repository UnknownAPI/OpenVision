// A picture that could not be fetched is asked for again, and then says why.
import { describe, expect, it, vi } from 'vitest';
import type { ImageInfo } from '$lib/bindings/ImageInfo';
import { Picture, type PixelSource } from './picture.svelte';

const info = (handle: number) => ({ handle, width: 4, height: 4 }) as unknown as ImageInfo;
const preview = { width: 4, height: 4, pixels: new Uint8ClampedArray(64) };

describe('a picture', () => {
  it('is asked for again when fetching it failed, and is then ready', async () => {
    vi.useFakeTimers();
    let calls = 0;
    const source = { fetchPreview: vi.fn(async () => (++calls === 1 ? Promise.reject(new Error('busy')) : preview)), fetchRegion: vi.fn() } as unknown as PixelSource;
    const picture = new Picture(source);
    picture.show(info(7));
    await vi.runAllTimersAsync();
    expect(calls).toBe(2);
    expect(picture.ready).toBe(true);
    expect(picture.problem).toBeNull();
    vi.useRealTimers();
  });

  it('says why after the last attempt, and not for one that is no longer shown', async () => {
    vi.useFakeTimers();
    const source = { fetchPreview: vi.fn(async () => Promise.reject(new Error('the image was released'))), fetchRegion: vi.fn() } as unknown as PixelSource;
    const picture = new Picture(source);
    picture.show(info(7));
    await vi.runAllTimersAsync();
    expect(source.fetchPreview).toHaveBeenCalledTimes(3);
    expect(picture.ready).toBe(false);
    expect(picture.problem).toContain('the image was released');
    picture.show(info(8));
    expect(picture.problem).toBeNull();
    vi.useRealTimers();
  });
});
