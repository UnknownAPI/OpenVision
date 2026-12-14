// What the test backend reads from the disk, for a page that has none.
const texts = import.meta.glob('../src/test/fixtures/*.json', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const bins = import.meta.glob('../src/test/fixtures/*.bin', { query: '?url', import: 'default', eager: true }) as Record<string, string>;
const bytes = new Map<string, Uint8Array>();
for (const [name, url] of Object.entries(bins)) bytes.set(name.split('/').at(-1)!, new Uint8Array(await (await fetch(url)).arrayBuffer()));
export function readFileSync(path: string): unknown {
  const name = path.split('/').at(-1)!;
  const text = texts[`../src/test/fixtures/${name}`];
  if (text !== undefined) return text;
  const held = bytes.get(name);
  if (!held) throw new Error(`no fixture ${name}`);
  return held;
}
export const resolve = (...parts: string[]) => parts.join('/');
