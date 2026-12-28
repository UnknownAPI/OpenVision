// What the checks found, put together: findings of one kind are one thing to
// look at, the gravest first. The report and the count on its tab are both
// this list.
import type { Finding } from '$lib/bindings/data/Finding';
import type { FindingLevel } from '$lib/bindings/data/FindingLevel';
import type { Reports } from '$lib/state/data.svelte';
import type { CheckPart } from '$lib/state/studio-forms.svelte';
import { sure, titled } from './show';

export interface Found {
  id: string;
  code: string;
  level: FindingLevel;
  title: string;
  says: string[];
  samples: string[];
  part: CheckPart;
}

const RANK: Record<FindingLevel, number> = { error: 0, warning: 1, info: 2 };

/** Findings of one kind are one. */
function gather(part: CheckPart, findings: Finding[]): Found[] {
  const by = new Map<string, Found>();
  for (const f of findings) {
    const one = by.get(f.code) ?? { id: `${part}-${f.code}`, code: f.code, level: f.level, title: titled(f.code), says: [], samples: [], part };
    if (RANK[f.level] < RANK[one.level]) one.level = f.level;
    if (!one.says.includes(f.message)) one.says.push(f.message);
    one.samples = [...new Set([...one.samples, ...(f.samples ?? [])])];
    by.set(f.code, one);
  }
  return [...by.values()];
}

export function foundIn(said: Partial<Reports>, className: (id: string) => string): Found[] {
  const all: Found[] = [];
  if (said.check) all.push(...gather('check', said.check.found.findings));
  if (said.leakage) all.push(...gather('leakage', said.leakage.found.findings));
  if (said.associations) all.push(...gather('associations', said.associations.found.findings));
  if (said.quality) all.push(...gather('quality', said.quality.found.findings));
  const repeats = said.duplicates?.found.groups.filter((g) => !g.intended) ?? [];
  if (repeats.length > 0)
    all.push({
      id: 'duplicates',
      code: 'duplicates',
      level: 'warning',
      title: 'Pictures that are there more than once',
      says: [`${repeats.length} ${repeats.length === 1 ? 'group' : 'groups'} of the same or nearly the same picture. A picture that counts twice weighs twice.`],
      samples: [...new Set(repeats.flatMap((g) => g.samples))],
      part: 'duplicates',
    });
  const doubtful = said.explore?.found.report.doubtful ?? [];
  if (doubtful.length > 0)
    all.push({
      id: 'doubtful',
      code: 'doubtful',
      level: 'warning',
      title: 'Labels that may be wrong',
      says: doubtful.map((d) => `${d.sample} is labelled ${className(d.label)}; ${sure(d.share)} of what looks like it is ${className(d.neighbours)}.`),
      samples: doubtful.map((d) => d.sample),
      part: 'explore',
    });
  return all.sort((a, b) => RANK[a.level] - RANK[b.level]);
}

/** What there is to look at; the rest is worth knowing. */
export const toLookAt = (found: Found[]): Found[] => found.filter((f) => f.level !== 'info');
