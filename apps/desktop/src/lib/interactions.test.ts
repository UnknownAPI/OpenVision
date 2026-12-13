// The interaction catalogue (docs/ux/interactions.json) stays readable for programs.
import { readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, it } from 'vitest';

const FIELDS = [
  'id', 'intention', 'workspace', 'preconditions', 'trigger', 'feedback', 'transient_state', 'result', 'validation', 'commit',
  'completion', 'cancellation', 'failure', 'undo', 'keyboard', 'reduced_motion', 'performance_target', 'verification', 'review',
];

it('every interaction of the catalogue says everything it has to', () => {
  const catalogue = JSON.parse(readFileSync(resolve('../../docs/ux/interactions.json'), 'utf8'));
  expect(catalogue.schema).toBe('openvision.interactions');
  const ids = catalogue.interactions.map((entry: { id: string }) => entry.id);
  expect(new Set(ids).size).toBe(ids.length);
  for (const entry of catalogue.interactions) expect(Object.keys(entry), entry.id).toEqual(FIELDS);
});
