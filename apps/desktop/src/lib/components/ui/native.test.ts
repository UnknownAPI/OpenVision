// Nothing in the window may look like the browser: a control of the platform
// is used through its component (docs/ux/design-system.md#controls).
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, it } from 'vitest';

const FORBIDDEN: [RegExp, string][] = [
  [/<select\b/, '<Select> of components/ui/select'],
  [/<datalist\b/, '<Suggest> of components/ui/field'],
  [/type="(color|number|range|date|time|datetime-local|month|week)"/, 'ColorPicker, NumberField, Slider or DateField of components/ui'],
  [/(?<![\w.])(alert|prompt|confirm)\(/, 'backend.confirm, which asks in the window'],
  [/type="checkbox"[^>]*class="[^"]*\b(size-[\d.]+|accent-primary)\b/, 'the checkbox of app.css, without a size or colour of its own'],
];

it('uses no control with the look of the browser', () => {
  const found: string[] = [];
  const look = (folder: string): void => {
    for (const entry of readdirSync(folder, { withFileTypes: true })) {
      const path = join(folder, entry.name);
      if (entry.isDirectory()) look(path);
      else if (entry.name.endsWith('.svelte') && !path.includes(join('components', 'ui')))
        readFileSync(path, 'utf8').split('\n').forEach((line, i) => {
          for (const [pattern, instead] of FORBIDDEN) if (pattern.test(line)) found.push(`${path}:${i + 1}: use ${instead}`);
        });
    }
  };
  look(join(process.cwd(), 'src'));
  expect(found).toEqual([]);
});
