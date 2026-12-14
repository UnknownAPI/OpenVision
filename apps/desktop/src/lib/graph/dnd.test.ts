import { afterEach, expect, it, vi } from 'vitest';
import { accepts, carry, dropped, letGo, NODE_MIME, pickUp, tray } from './dnd.svelte';

const transfer = () => {
  const data = new Map<string, string>();
  return { setData: (k: string, v: string) => void data.set(k, v), getData: (k: string) => data.get(k) ?? '', get types() { return [...data.keys()]; }, effectAllowed: 'none' };
};
const event = (dataTransfer: unknown) => ({ dataTransfer }) as DragEvent;
afterEach(() => {
  letGo();
  vi.unstubAllGlobals();
});

it('knows what is dragged before it is dropped, and follows it once per frame', () => {
  const frames: FrameRequestCallback[] = [];
  vi.stubGlobal('requestAnimationFrame', (f: FrameRequestCallback) => frames.push(f));
  vi.stubGlobal('cancelAnimationFrame', (n: number) => void (frames[n - 1] = () => undefined));
  const hand = transfer();
  pickUp(event(hand), 'node', 'std.math.add');
  expect(tray.held).toEqual({ kind: 'node', id: 'std.math.add', over: null });
  for (let x = 1; x <= 5; x++) carry({ x, y: 0 });
  frames.forEach((f) => f(0));
  expect(tray.held?.over).toEqual({ x: 5, y: 0 });
  expect(accepts(event(hand))).toBe(true);
  expect(dropped(event(hand))).toEqual({ kind: 'node', id: 'std.math.add' });
  // A movement still waiting for its frame does not bring it back.
  carry({ x: 9, y: 9 });
  letGo();
  frames.forEach((f) => f(0));
  expect(tray.held).toBeNull();
});

it('takes what comes from another window, and nothing else', () => {
  const other = transfer();
  other.setData(NODE_MIME, 'std.image.load');
  expect(dropped(event(other))?.id).toBe('std.image.load');
  const text = transfer();
  text.setData('text/plain', 'hello');
  expect(accepts(event(text))).toBe(false);
  expect(dropped(event(text))).toBeNull();
});
