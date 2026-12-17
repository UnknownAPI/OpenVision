// The interaction catalogue (docs/ux/interactions.json) stays readable for
// programs, and docs/ux/interactions.md says the same to people:
// OV_UPDATE_GENERATED=1 pnpm test interactions writes it anew.
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { expect, it } from 'vitest';

const FIELDS = [
  'id', 'intention', 'workspace', 'preconditions', 'trigger', 'feedback', 'transient_state', 'result', 'validation', 'commit',
  'completion', 'cancellation', 'failure', 'undo', 'keyboard', 'reduced_motion', 'performance_target', 'verification', 'review',
];
type Entry = Record<string, string | boolean | null>;
const catalogue: { schema: string; interactions: Entry[] } = JSON.parse(readFileSync(resolve('../../docs/ux/interactions.json'), 'utf8'));

it('every interaction of the catalogue says everything it has to', () => {
  expect(catalogue.schema).toBe('openvision.interactions');
  const ids = catalogue.interactions.map((entry) => entry.id);
  expect(new Set(ids).size).toBe(ids.length);
  for (const entry of catalogue.interactions) expect(Object.keys(entry), String(entry.id)).toEqual(FIELDS);
});

it('names as its verification only tests and scenarios that exist', () => {
  const missing = catalogue.interactions.flatMap((entry) =>
    [...String(entry.verification).matchAll(/\b((?:e2e|bench|src)\/[\w/.-]+\.(?:mjs|ts))/g)].map((m) => m[1]!).filter((path) => !existsSync(resolve(path))).map((path) => `${entry.id}: ${path}`),
  );
  expect(missing).toEqual([]);
});

it('covers every place of the window and the ways that cross them', () => {
  const ids = catalogue.interactions.map((entry) => String(entry.id));
  for (const prefix of ['graph.', 'viewer.', 'annotate.', 'property.', 'dataset.', 'study.', 'train.', 'calibration.', 'studio.', 'debug.', 'experiment.', 'tasks.', 'command.', 'window.'])
    expect(ids.some((id) => id.startsWith(prefix)), prefix).toBe(true);
});

it('the catalogue for people is the one for programs', () => {
  const said = (value: string | boolean | null | undefined) => (value === null || value === undefined ? 'none' : value === true ? 'yes' : value === false ? 'no' : value);
  const spoken = (field: string) => field[0]!.toUpperCase() + field.slice(1).replaceAll('_', ' ');
  const text = [
    '# Interactions',
    '',
    'Made from [interactions.json](interactions.json), never edited by hand.',
    ...catalogue.interactions.flatMap((entry) => ['', `## ${entry.intention}`, '', `\`${entry.id}\``, '', ...FIELDS.slice(2).map((field) => `- **${spoken(field)}:** ${said(entry[field])}`)]),
    '',
  ].join('\n');
  const file = resolve('../../docs/ux/interactions.md');
  if (process.env.OV_UPDATE_GENERATED) writeFileSync(file, text);
  expect(readFileSync(file, 'utf8').replaceAll('\r\n', '\n')).toBe(text);
});
