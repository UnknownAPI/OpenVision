// The design system in the code (docs/ux/design-system.md): one type scale, sizes and
// spaces as steps of `--spacing`, motion by transitions that can be turned back, and a
// look under the pointer and held down for everything that is pressed. Like
// native.test.ts, these read the sources: what is not written cannot drift.
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative, sep } from 'node:path';
import { describe, expect, it } from 'vitest';

const SRC = join(process.cwd(), 'src');
const UI = join(SRC, 'lib', 'components', 'ui');
const css = readFileSync(join(SRC, 'app.css'), 'utf8');

function files(folder: string, ending = '.svelte'): string[] {
  return readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    return entry.isDirectory() ? files(path, ending) : entry.name.endsWith(ending) ? [path] : [];
  });
}
const name = (path: string) => relative(SRC, path).split(sep).join('/');
const style = (source: string) => source.match(/<style>([\s\S]*?)<\/style>/)?.[1] ?? '';
const markup = (source: string) => source.replace(/<style>[\s\S]*?<\/style>/, '');

/** The rules of a style sheet with their selectors, innermost first (no nesting is needed here). */
function rules(sheet: string): { selector: string; body: string }[] {
  const out: { selector: string; body: string }[] = [];
  const plain = sheet.replace(/\/\*[\s\S]*?\*\//g, '');
  for (const m of plain.matchAll(/([^{}]+)\{([^{}]*)\}/g)) out.push({ selector: m[1]!.trim(), body: m[2]! });
  return out;
}
function declarations(body: string): [string, string][] {
  return [...body.matchAll(/(?:^|;)\s*([a-z-]+)\s*:\s*([^;]+)/g)].map((m) => [m[1]!, m[2]!.trim()]);
}
/** What lies between `{` after `start` and the brace that closes it. */
function block(sheet: string, start: string): string {
  const from = sheet.indexOf(start);
  if (from < 0) return '';
  const open = sheet.indexOf('{', from);
  let depth = 0;
  for (let i = open; i < sheet.length; i++) {
    if (sheet[i] === '{') depth++;
    else if (sheet[i] === '}' && --depth === 0) return sheet.slice(open + 1, i);
  }
  return '';
}

describe('type', () => {
  // Files that still write a size of their own, each with why. Nothing may be added to
  // this list; a file leaves it when its sizes are those of the scale.
  const NOT_YET: Record<string, string> = {
    // Owned by other parts of the work, to be moved to the scale with them.
    'lib/graph/': 'graph canvas: a node far away says its name in 32 px, nodes keep their size in pixels',
    'lib/data/': 'dataset studio',
    'lib/studio/': 'calibration and vision studios',
    'lib/train/': 'training studio',
    'lib/versions/': 'versions and changes of a project',
    'lib/learn/': 'pages of the learning centre: reading sizes of their own (13 to 22 px)',
    'lib/interface/': 'arrangement pages',
    'lib/panels/ExperimentPanel.svelte': 'experiments',
    'lib/panels/WorkflowPanel.svelte': 'workflow panel: a count in 18 px',
    'lib/panels/DatasetPanel.svelte': 'dataset panel',
    'lib/panels/DebugPanel.svelte': 'debugger',
    'lib/panels/Changes.svelte': 'changes of a workflow',
    'lib/panels/Recordings.svelte': 'recordings',
    'lib/panels/ImageViewer.svelte': 'the picture',
    'lib/panels/ImageAnalysis.svelte': 'the picture',
    'lib/panels/ViewerTools.svelte': 'the picture',
    'lib/panels/MeasurePanel.svelte': 'the picture',
    'lib/panels/OverlayLayers.svelte': 'the picture',
    'lib/panels/EditCard.svelte': 'the picture',
    'lib/panels/MoreTools.svelte': 'the picture',
    'lib/panels/PlotView.svelte': 'plots: marks drawn in SVG',
    'lib/panels/NodeTile.svelte': 'node library tiles',
    'lib/shell/ProjectExplorer.svelte': 'project files',
  };
  const excepted = (file: string) => Object.keys(NOT_YET).some((key) => file.startsWith(key));
  const ARBITRARY = /\btext-\[\d*\.?\d+(px|rem|em)\]/g;
  const OFF_SCALE = /\btext-(lg|xl|[2-9]xl)\b/g;
  const LITERAL = /font(-size)?\s*:[^;]*\b\d*\.?\d+(px|rem|em)\b/g;

  it('has four sizes as tokens, none smaller than 11 px', () => {
    const theme = block(css, '@theme {');
    const sizes = Object.fromEntries([...theme.matchAll(/--text-([\w]+):\s*([\d.]+)px;/g)].map((m) => [m[1], Number(m[2])]));
    expect(sizes).toEqual({ '2xs': 11, xs: 12, sm: 13, base: 16 });
    expect(css).toMatch(/body \{[^}]*font-size: var\(--text-xs\)/);
  });

  it('is written from the scale, in components/ui and the shell, and everywhere not listed', () => {
    const found: string[] = [];
    for (const path of files(SRC)) {
      const file = name(path);
      if (excepted(file)) continue;
      const source = readFileSync(path, 'utf8');
      for (const m of markup(source).matchAll(ARBITRARY)) found.push(`${file}: ${m[0]}`);
      for (const m of markup(source).matchAll(OFF_SCALE)) found.push(`${file}: ${m[0]}`);
      for (const m of style(source).matchAll(LITERAL)) found.push(`${file}: ${m[0]}`);
    }
    expect(found).toEqual([]);
  });

  it('is written from the scale in app.css, but for the name of a node far away', () => {
    const found = rules(css)
      .filter(({ selector }) => !selector.includes("[data-far='true']"))
      .flatMap(({ selector, body }) => declarations(body).filter(([p, v]) => /^font(-size)?$/.test(p) && /\d(px|rem|em)\b/.test(v)).map(([p, v]) => `${selector} { ${p}: ${v} }`));
    expect(found).toEqual([]);
  });

  it('sees what it is for', () => {
    const sample = '<span class="text-[11px] text-lg text-2xs">a</span><style>.a { font-size: 13px; } .b { font: 400 var(--text-xs) / 1.4 x; }</style>';
    expect([...markup(sample).matchAll(ARBITRARY), ...markup(sample).matchAll(OFF_SCALE), ...style(sample).matchAll(LITERAL)].map((m) => m[0])).toEqual(['text-[11px]', 'text-lg', 'font-size: 13px']);
  });

  it('lists only files that exist', () => {
    const all = files(SRC).map(name);
    for (const key of Object.keys(NOT_YET)) expect(all.some((file) => file.startsWith(key)), key).toBe(true);
  });
});

describe('spaces and sizes', () => {
  const GUARDED = /^(padding|margin|gap|row-gap|column-gap|height|width|min-height|inset|top|right|bottom|left)(-[a-z-]+)?$/;
  /** Lengths that are not steps of `--spacing`; hairlines up to 3 px are lines, not spaces. */
  function loose(value: string): string[] {
    const bare = value.replace(/--spacing\([^)]*\)/g, '').replace(/calc\(var\(--spacing\)\s*\*\s*[^)]*\)/g, '');
    return [...bare.matchAll(/(-?\d*\.?\d+)(px|rem|em)\b/g)].filter((m) => !(m[2] === 'px' && Math.abs(Number(m[1])) <= 3)).map((m) => m[0]);
  }
  const checked = (sheet: string, where: string) =>
    rules(sheet)
      .filter(({ selector }) => !selector.includes('::') && !selector.startsWith('@') && !/^(from|to|\d+%)$/.test(selector))
      .flatMap(({ selector, body }) =>
        declarations(body)
          .filter(([p]) => GUARDED.test(p))
          .flatMap(([p, v]) => loose(v).map((l) => `${where} ${selector} { ${p}: ${v} } (${l})`)),
      );

  it('are steps of --spacing in the controls of app.css', () => {
    const controls = block(css, '@layer components {');
    expect(controls.length).toBeGreaterThan(1000);
    const shared = rules(css)
      .filter(({ selector }) => /^(\.ov-(row|part|side|pick|chip|actions|modified)|:is\(\.ov-menu)/.test(selector))
      .map(({ selector, body }) => `${selector} {${body}}`)
      .join('\n');
    expect([...checked(controls, 'app.css'), ...checked(shared, 'app.css')]).toEqual([]);
  });

  it('are steps of --spacing in components/ui', () => {
    const ARBITRARY = /\b(-?(p|px|py|pt|pr|pb|pl|m|mx|my|mt|mr|mb|ml|gap|gap-x|gap-y|h|w|size|min-h|min-w|inset|top|left|right|bottom|space-x|space-y))-\[\d*\.?\d+(px|rem)\]/g;
    const found: string[] = [];
    for (const path of files(UI)) {
      const source = readFileSync(path, 'utf8');
      for (const m of markup(source).matchAll(ARBITRARY)) found.push(`${name(path)}: ${m[0]}`);
      found.push(...checked(style(source), name(path)));
    }
    expect(found).toEqual([]);
  });

  it('sees what it is for', () => {
    expect(checked('.a { padding: 0.5rem 2px; height: calc(var(--spacing) * 7); } .b::before { width: 9px; } .c { gap: --spacing(2); margin: 6px; }', 'x')).toEqual([
      'x .a { padding: 0.5rem 2px } (0.5rem)',
      'x .c { margin: 6px } (6px)',
    ]);
  });

  it('name the sizes of controls, rows and icons as steps', () => {
    const root = block(css, ':root {');
    const steps = Object.fromEntries([...root.matchAll(/--size-([\w-]+):\s*([\d.]+);/g)].map((m) => [m[1], Number(m[2])]));
    expect(steps).toEqual({ 'icon-xs': 3, 'icon-sm': 3.5, icon: 4, 'control-xs': 6, field: 6.5, row: 7, control: 8, 'control-lg': 9 });
    expect(block(css, '.ov-field {')).toContain('calc(var(--spacing) * var(--size-field))');
  });
});

describe('motion', () => {
  it('opens and closes a popup by transitions, which a reversal takes back from where they are', () => {
    const popup = block(css, '.ov-popup {');
    expect(popup).not.toMatch(/animation/);
    expect(popup).toMatch(/transition:[^;]*opacity[^;]*display var\(--motion-menu\) allow-discrete[^;]*overlay/);
    expect(css).toMatch(/@starting-style \{\s*\.ov-popup \{/);
    expect(block(css, '.ov-popup.hidden {')).toMatch(/opacity: 0;[\s\S]*pointer-events: none;[\s\S]*var\(--motion-exit\)/);
  });

  it('has no keyframes for what comes and goes, in components/ui and the shell', () => {
    // A keyframe animation runs to its end whatever happens meanwhile. Allowed: what
    // turns while something works (Live), which stops by itself.
    const ALLOWED = ['lib/components/ui/live/live.svelte'];
    const found = [...files(UI), ...files(join(SRC, 'lib', 'shell'))]
      .filter((path) => !ALLOWED.includes(name(path)) && /@keyframes|animation:/.test(style(readFileSync(path, 'utf8'))))
      .map(name);
    expect(found).toEqual([]);
    expect(css.match(/@keyframes (\S+)/g)).toEqual(['@keyframes ov-late']);
  });

  it('gives way to reduced motion', () => {
    expect(block(css, '@media (prefers-reduced-motion: reduce) {')).toMatch(/transition-duration: 0s !important;[\s\S]*animation-duration: 0s !important;/);
  });
});

describe('hover and pressed', () => {
  const all = rules(css).map((r) => r.selector);
  it.each([
    ['.ov-quiet', /\.ov-quiet:hover/, /\.ov-quiet:active/],
    ['.ov-pick', /\.ov-pick > button:hover/, /\.ov-pick > button:active/],
    ['.ov-chip', /button\.ov-chip:hover/, /button\.ov-chip:active/],
    ['.ov-menu', /\.ov-menu > \.contents\) > button:hover/, /\.ov-menu > \.contents\) > button:active/],
    ['.ov-side', /\.ov-side li:has\(> button\):hover/, /\.ov-side li:has\(> button:active\)/],
    ['.ov-part', /\.ov-part > summary:hover/, /\.ov-part > summary:active/],
    ['options of a list', /\[role='option'\]\[data-here\]/, /\[role='option'\]:active/],
    ['.ov-choice', /\.ov-choice:hover/, /\.ov-choice:active/],
    ['checkbox and radio', /:not\(:checked, :disabled\):hover/, /:not\(:disabled\):active/],
  ])('%s', (_, hover, pressed) => {
    expect(all.some((s) => hover.test(s))).toBe(true);
    expect(all.some((s) => pressed.test(s))).toBe(true);
  });

  it('every variant of Button', () => {
    const source = readFileSync(join(UI, 'button', 'button.svelte'), 'utf8');
    const variants = [...block(source, 'variant: {').matchAll(/(\w+): "([^"]*)"/g)];
    expect(variants.map((v) => v[1])).toEqual(['default', 'outline', 'secondary', 'ghost', 'destructive', 'link']);
    for (const [, variant, classes] of variants) {
      expect(classes, variant).toMatch(/(^| )hover:/);
      expect(classes, variant).toMatch(/(^| )active:/);
    }
  });

  it.each([
    ['switcher/switcher.svelte', ['.switch:hover', '.switch:active', '.row:hover', '.row:active']],
    ['live/live.svelte', ['.live:hover', '.live:active']],
    ['field/tags.svelte', ['.tag button:hover', '.tag button:active']],
    ['color/color.svelte', ['.one:hover', '.one:active', '.patch:active']],
  ])('%s', (file, selectors) => {
    const sheet = rules(style(readFileSync(join(UI, file), 'utf8'))).map((r) => r.selector).join('\n');
    for (const s of selectors) expect(sheet, s).toContain(s);
  });

  it('pressed has a token of its own in both themes', () => {
    expect(block(css, ':root {')).toMatch(/--pressed:/);
    expect(block(css, '.dark {')).toMatch(/--pressed:/);
  });
});
