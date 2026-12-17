import '@testing-library/jest-dom/vitest';
import { cleanup } from '@testing-library/svelte';
import { afterEach } from 'vitest';

// Unmount whatever a test rendered before the next one starts.
afterEach(cleanup);

// happy-dom does not count a chosen option as `:checked`, which is what
// Svelte asks a select for when its value is bound.
const query = HTMLSelectElement.prototype.querySelector;
HTMLSelectElement.prototype.querySelector = function (this: HTMLSelectElement, selector: string) {
  return selector === ':checked' ? (this.options[this.selectedIndex] ?? null) : query.call(this, selector);
} as typeof query;

// happy-dom rejects the `finished` promise of every animation that is
// cancelled, also when nobody asked for it; a browser makes that promise only
// when it is read. A transition that is turned back (a panel that goes while it
// comes) would otherwise fail a test that did nothing wrong.
const animate = Element.prototype.animate;
if (typeof animate === 'function') {
  Element.prototype.animate = function (this: Element, ...args: Parameters<typeof animate>) {
    const animation = animate.apply(this, args);
    animation.finished?.catch((error: unknown) => {
      if (!(error instanceof Error && error.name === 'AbortError')) throw error;
    });
    return animation;
  } as typeof animate;
}
