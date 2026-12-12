import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, it } from 'vitest';

// `calibration.mjs` was once believed to run in CI and did not.
it('CI runs every scenario of `pnpm e2e`', () => {
  const scripts = JSON.parse(readFileSync(resolve('package.json'), 'utf8')).scripts as Record<string, string>;
  const scenarios = [...(scripts.e2e ?? '').matchAll(/e2e\/([\w-]+\.mjs)/g)].map((m) => m[1]);
  const ci = readFileSync(resolve('../../.github/workflows/ci.yml'), 'utf8');
  expect(scenarios.length).toBeGreaterThan(20);
  expect(scenarios.filter((s) => !ci.includes(`run: node apps/desktop/e2e/${s}`))).toEqual([]);
});
