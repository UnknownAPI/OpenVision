// What moves, moves less for one who asked for that: everywhere, also where
// the movement is made by a script and no style sheet can stop it.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterEach, expect, it, vi } from 'vitest';
import { glide, sheet, still } from './motion';

afterEach(() => vi.unstubAllGlobals());
const asked = (less: boolean) => {
  vi.stubGlobal('matchMedia', () => ({ matches: less }));
  Element.prototype.animate ??= (() => undefined) as never;
};

it('less movement is none of the view and none of the sheets', () => {
  asked(true);
  expect([still(), glide(200), sheet(document.body, { x: 10 }).duration]).toEqual([true, 0, 0]);
  asked(false);
  expect([still(), glide(200)]).toEqual([false, 200]);
});

it('every movement a script makes asks first', () => {
  const root = join(process.cwd(), 'src');
  const files = readdirSync(root, { recursive: true, encoding: 'utf8' }).filter((f) => /\.(svelte|ts)$/.test(f) && !f.includes('.test.') && !f.includes('bindings'));
  const bare: string[] = [];
  for (const file of files) {
    const text = readFileSync(join(root, file), 'utf8');
    for (const line of text.split('\n')) {
      if (/duration: [1-9]\d*\b/.test(line) || /behavior: 'smooth'/.test(line)) if (!/\bstill\(\)/.test(text)) bare.push(`${file}: ${line.trim()}`);
    }
  }
  expect(files.length).toBeGreaterThan(100);
  expect(bare).toEqual([]);
});
