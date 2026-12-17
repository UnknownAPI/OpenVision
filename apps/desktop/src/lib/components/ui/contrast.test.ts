// Contrast of the application's own colours, computed from the tokens in app.css for
// both themes (WCAG 2.2: 4.5 for text, 3 for what identifies a control and for the
// focus ring). A colour with transparency is laid on the ground it is used on, in sRGB
// as the browser does. The table in docs/ux/design-system.md#contrast is this test.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

const css = readFileSync(join(process.cwd(), 'src', 'app.css'), 'utf8');
const body = (start: string) => {
  const from = css.indexOf(start);
  return css.slice(css.indexOf('{', from) + 1, css.indexOf('}', from));
};
const tokens = (text: string) => Object.fromEntries([...text.matchAll(/--([\w-]+):\s*([^;]+);/g)].map((m) => [m[1]!, m[2]!.trim()]));
const light = tokens(body(':root {'));
const THEMES = { light, dark: { ...light, ...tokens(body('.dark {')) } };

type Rgba = { rgb: [number, number, number]; a: number };
/** OKLCH to gamma-encoded sRGB (Björn Ottosson's OKLab), clipped to the gamut. */
export function parse(color: string): Rgba {
  const m = color.match(/^oklch\(([\d.]+) ([\d.]+) ([\d.]+)(?: \/ ([\d.]+))?\)$/);
  if (!m) throw new Error(`not an oklch colour: ${color}`);
  const [L, C, H] = [Number(m[1]), Number(m[2]), (Number(m[3]) * Math.PI) / 180];
  const [A, B] = [C * Math.cos(H), C * Math.sin(H)];
  const l = (L + 0.3963377774 * A + 0.2158037573 * B) ** 3;
  const s = (L - 0.0894841775 * A - 1.291485548 * B) ** 3;
  const k = (L - 0.1055613458 * A - 0.0638541728 * B) ** 3;
  const linear = [4.0767416621 * l - 3.3077115913 * k + 0.2309699292 * s, -1.2684380046 * l + 2.6097574011 * k - 0.3413193965 * s, -0.0041960863 * l - 0.7034186147 * k + 1.707614701 * s];
  const encode = (v: number) => {
    const c = Math.min(1, Math.max(0, v));
    return c <= 0.0031308 ? 12.92 * c : 1.055 * c ** (1 / 2.4) - 0.055;
  };
  return { rgb: linear.map(encode) as [number, number, number], a: m[4] === undefined ? 1 : Number(m[4]) };
}
const over = (top: Rgba, under: [number, number, number]): [number, number, number] => top.rgb.map((v, i) => v * top.a + under[i]! * (1 - top.a)) as [number, number, number];
const luminance = (rgb: [number, number, number]) => {
  const [r, g, b] = rgb.map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
};
export const ratio = (a: [number, number, number], b: [number, number, number]) => {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi! + 0.05) / (lo! + 0.05);
};
const withAlpha = (color: Rgba, a: number): Rgba => ({ rgb: color.rgb, a: color.a * a });

function theme(t: Record<string, string>) {
  const c = (name: string) => parse(t[name]!);
  const solid = (name: string) => c(name).rgb;
  const [background, panel] = [solid('background'), solid('panel')];
  /** Every ground text lies on: the sheets, and what is laid on a sheet or on the ground. */
  const grounds: Record<string, [number, number, number]> = {
    background,
    panel,
    card: solid('card'),
    popover: solid('popover'),
    muted: solid('muted'),
    'field on panel': over(c('field'), panel),
    'field on background': over(c('field'), background),
    'accent (hover) on panel': over(c('accent'), panel),
    'pressed on panel': over(c('pressed'), panel),
    'chosen on panel': over(c('chosen'), panel),
  };
  const text = (name: string) => Math.min(...Object.values(grounds).map((g) => ratio(over(c(name), g), g)));
  return { c, solid, grounds, text, panel, background };
}

describe.each(Object.entries(THEMES))('%s theme', (_, t) => {
  const { c, solid, grounds, text, panel } = theme(t);

  it.each(['foreground', 'muted-foreground', 'primary', 'destructive', 'success', 'warning'])('%s as text on every ground: at least 4.5', (name) => {
    expect(text(name)).toBeGreaterThanOrEqual(4.5);
  });

  it.each(['primary', 'primary-hover', 'primary-pressed'])('text of the main button on %s: at least 4.5', (ground) => {
    expect(ratio(solid('primary-foreground'), solid(ground))).toBeGreaterThanOrEqual(4.5);
  });

  it('text of a second button, of a hint, of a destructive button: at least 4.5', () => {
    expect(ratio(solid('secondary-foreground'), solid('secondary'))).toBeGreaterThanOrEqual(4.5);
    expect(ratio(solid('background'), solid('foreground'))).toBeGreaterThanOrEqual(4.5);
    // The grounds of the destructive button: at rest, under the pointer, held down.
    for (const a of [0.1, 0.12, 0.15, 0.16, 0.2]) {
      const ground = over(withAlpha(c('destructive'), a), panel);
      expect(ratio(over(c('destructive'), ground), ground), `destructive on ${a}`).toBeGreaterThanOrEqual(4.5);
    }
  });

  it('the focus ring against every ground: at least 3', () => {
    for (const [name, g] of Object.entries(grounds)) expect(ratio(over(c('ring'), g), g), name).toBeGreaterThanOrEqual(3);
  });

  it('what identifies a choice: at least 3 (checkbox edge, a checked box, the knob of a switch)', () => {
    const field = over(c('field'), panel);
    // `box-shadow: inset 0 0 0 1.25px` of muted-foreground at 70 % over the field.
    expect(ratio(over(withAlpha(c('muted-foreground'), 0.7), field), panel)).toBeGreaterThanOrEqual(3);
    expect(ratio(solid('primary'), panel)).toBeGreaterThanOrEqual(3);
    expect(ratio(solid('muted-foreground'), field)).toBeGreaterThanOrEqual(3);
  });

  it('the edge of a field against every sheet it lies on: at least 3', () => {
    // `--field-edge`, muted-foreground at 70 % over the field: `.ov-field`, `Input` and fields drawn by hand.
    expect(css).toContain('--field-edge: color-mix(in oklab, var(--muted-foreground) 70%, transparent);');
    expect(css).toMatch(/\.ov-field \{[^}]*box-shadow: inset 0 0 0 1px var\(--field-edge\)/);
    for (const name of ['background', 'panel', 'card', 'popover']) {
      const sheet = solid(name);
      const edge = over(withAlpha(c('muted-foreground'), 0.7), over(c('field'), sheet));
      expect(ratio(edge, sheet), name).toBeGreaterThanOrEqual(3);
    }
  });
});
