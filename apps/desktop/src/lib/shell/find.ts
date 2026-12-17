// How well something is named by what was typed. Every word has to be found;
// one at the start of the name counts most, then the start of another word.
export interface Named {
  name: string;
  /** Found by these too, after the name. */
  also?: string;
}

export function score(words: readonly string[], thing: Named): number {
  const name = thing.name.toLowerCase();
  const also = (thing.also ?? '').toLowerCase();
  let all = 0;
  for (const word of words) {
    const at = name.indexOf(word);
    if (at === 0) all += 100;
    else if (at > 0) all += /[\s_\-./(]/.test(name[at - 1]!) ? 60 : 30;
    else if (also.includes(word)) all += 10;
    else return 0;
  }
  return all - Math.min(9, name.length / 12);
}

export function best<T extends Named>(text: string, things: readonly T[], most: number): T[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (words.length === 0) return things.slice(0, most);
  return things
    .map((thing, i) => ({ thing, i, good: score(words, thing) }))
    .filter((found) => found.good > 0)
    .sort((a, b) => b.good - a.good || a.i - b.i)
    .slice(0, most)
    .map((found) => found.thing);
}
