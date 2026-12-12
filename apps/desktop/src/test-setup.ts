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
