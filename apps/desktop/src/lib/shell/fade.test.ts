import { afterEach, describe, expect, it } from 'vitest';
import { fadeScrolling, hiddenEdges, mark, scrollAxes } from './fade';

/** A scroll area of 100 × 100 with content of the given size, scrolled as given. */
function area({ height = 300, width = 100, top = 0, left = 0, overflow = 'auto' } = {}) {
  const element = document.createElement('div');
  element.style.overflowY = overflow;
  const sizes = { scrollHeight: height, scrollWidth: width, clientHeight: 100, clientWidth: 100, offsetWidth: 100, scrollTop: top, scrollLeft: left };
  for (const [key, value] of Object.entries(sizes)) Object.defineProperty(element, key, { configurable: true, writable: true, value });
  document.body.append(element);
  return element;
}
const frame = () => new Promise((done) => requestAnimationFrame(() => done(null)));

afterEach(() => document.body.replaceChildren());

describe('fades of what scrolls', () => {
  it('knows a scroll area by its computed overflow, and leaves fields alone', () => {
    expect(scrollAxes(area())).toBe('y');
    const both = area();
    both.style.overflowX = 'auto';
    expect(scrollAxes(both)).toBe('xy');
    // Content that fits across gets no mask across.
    mark(both, 'xy');
    expect(both.dataset.fade).toBe('y');
    mark(area({ height: 100 }), 'y');
    expect(document.body.lastElementChild?.getAttribute('data-fade')).toBe('none');
    expect(scrollAxes(area({ overflow: 'hidden' }))).toBe('');
    const text = document.createElement('textarea');
    text.style.overflow = 'auto';
    expect(scrollAxes(text)).toBe('');
  });

  it('fades only an edge past which something is hidden', () => {
    expect(hiddenEdges(area({ top: 0 }))).toMatchObject({ top: false, bottom: true });
    expect(hiddenEdges(area({ top: 100 }))).toMatchObject({ top: true, bottom: true });
    expect(hiddenEdges(area({ top: 200 }))).toMatchObject({ top: true, bottom: false });
    // Half a pixel short of the end, as fractional scaling leaves it, is the end.
    expect(hiddenEdges(area({ top: 199.5 }))).toMatchObject({ bottom: false });
    expect(hiddenEdges(area({ height: 100 }))).toMatchObject({ top: false, bottom: false });
  });

  it('writes the edges into the style only when one of them changes', () => {
    const element = area({ top: 0 });
    mark(element, 'y');
    expect(element.dataset.fade).toBe('y');
    expect(element.style.getPropertyValue('--ov-fade-top')).toBe('1');
    expect(element.style.getPropertyValue('--ov-fade-bottom')).toBe('0');
    element.style.setProperty('--ov-fade-top', 'untouched');
    Object.defineProperty(element, 'scrollTop', { value: 50 });
    mark(element, 'y');
    expect(element.style.getPropertyValue('--ov-fade-top')).toBe('0');
    element.style.setProperty('--ov-fade-top', 'untouched');
    Object.defineProperty(element, 'scrollTop', { value: 60 });
    mark(element, 'y');
    expect(element.style.getPropertyValue('--ov-fade-top')).toBe('untouched');
  });

  it('finds the scroll areas of the window as they come, follows their scrolling and lets them go', async () => {
    const stop = fadeScrolling(document);
    const element = area({ top: 0 });
    element.className = 'overflow-y-auto';
    await frame();
    await frame();
    expect(element.dataset.fade).toBe('y');
    expect(element.style.getPropertyValue('--ov-fade-bottom')).toBe('0');
    Object.defineProperty(element, 'scrollTop', { value: 200 });
    element.dispatchEvent(new Event('scroll'));
    await frame();
    expect(element.style.getPropertyValue('--ov-fade-top')).toBe('0');
    expect(element.style.getPropertyValue('--ov-fade-bottom')).toBe('1');
    stop();
    expect(element.dataset.fade).toBeUndefined();
    expect(element.style.getPropertyValue('--ov-fade-top')).toBe('');
  });
});
