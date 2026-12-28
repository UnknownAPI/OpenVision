<script lang="ts">
  // What is wrong with the dataset, as a report that fills itself: what there
  // is to look at comes first, each with its pictures and a way to put it
  // right; what was looked for and not found is one folded line. It changes
  // nothing by itself.
  import Check from '@lucide/svelte/icons/check';
  import RefreshCw from '@lucide/svelte/icons/refresh-cw';
  import { untrack } from 'svelte';
  import type { Row } from '$lib/bindings/data/Row';
  import { Button } from '$lib/components/ui/button';
  import type { DataModel } from '$lib/state/data.svelte';
  import { CHECKS } from '$lib/state/studio-forms.svelte';
  import type { TypeMap } from '$lib/types';
  import DataThumb from './DataThumb.svelte';
  import Empty from './Empty.svelte';
  import { foundIn, toLookAt, type Found } from './findings';
  import Options from './Options.svelte';
  import { words } from './show';

  let { data, types }: { data: DataModel; types: TypeMap } = $props();
  const form = $derived(data.forms.check);
  const said = $derived(data.reports);

  // It fills itself, and again after a change; what takes long waits to be asked.
  $effect(() => {
    void [form.of, data.busy === null, form.count];
    untrack(() => void form.look(false));
  });
  const old = $derived(CHECKS.filter((p) => form.state(p) === 'old'));

  interface Fix {
    title: string;
    does: () => unknown;
    changes?: boolean;
  }
  type Card = Found & { fixes: Fix[] };
  /** What can be done about it, by what was found. */
  function fixes(code: string, samples: string[]): Fix[] {
    const listed = { is: 'listed' as const, samples };
    if (code === 'duplicates') {
      const repeats = said.duplicates!.found.groups.filter((g) => !g.intended);
      return [
        { title: 'They are meant to be', changes: true, does: () => data.edit({ edit: 'batch', summary: `mark ${repeats.length} groups as intended duplicates`, edits: repeats.map((g) => ({ edit: 'mark_repeats' as const, samples: g.samples })) }) },
        { title: 'Look at each group', does: () => data.shows('check-duplicates') },
      ];
    }
    if (code === 'doubtful') return [{ title: 'Look at the labels', does: () => data.leadTo([listed], 'label') }];
    if (code === 'missing-labels') return [{ title: 'Label them', does: () => (data.go('label'), data.label.look('bare')) }];
    if (code === 'undecided-proposal') return [{ title: 'Decide on them', does: () => (data.go('label'), data.label.look('suggested')) }];
    if (code.endsWith('-across-partitions')) return [{ title: 'Divide again…', does: () => data.shows('split') }];
    if (code === 'class-imbalance') return [{ title: 'Classes in full', does: () => data.shows('check-quality') }];
    if (code === 'possible-confounder') return [{ title: 'See how strong it is', does: () => data.shows('check-associations') }];
    if (code === 'missing-metadata' || code === 'invalid-metadata') return samples.length > 0 ? [{ title: 'Fill it in', does: () => data.lead(samples) }] : [{ title: 'Sample metadata', does: () => data.shows('fields') }];
    if (code === 'missing-measurement' || code.includes('annotation') || code.includes('landmark') || code.includes('geometry') || code === 'outside-image' || code === 'unexpected-count') return samples.length > 0 ? [{ title: 'Correct them', does: () => data.annotateAmong(null, [listed]) }] : [];
    return [];
  }
  const found = $derived(foundIn(said, (id) => data.className(id)));
  const cards = $derived<Card[]>(found.map((f) => ({ ...f, fixes: fixes(f.code, f.samples) })));
  const grave = $derived(toLookAt(cards) as Card[]);
  const notes = $derived(cards.filter((c) => c.level === 'info'));

  // What was looked for and is not there.
  const RULES: Record<string, string> = { 'openvision.check.annotations': 'annotations that break a rule of their class', 'openvision.check.annotation_quality': 'annotations that overlap, lie outside or are unusually large or small' };
  const clear = $derived([
    ...(said.check && said.check.found.findings.length === 0 ? said.check.found.rules.map((r) => RULES[r] ?? r) : []),
    ...(said.leakage && said.leakage.found.findings.length === 0 ? said.leakage.found.looked_at.map((l) => `${l} in two partitions`) : []),
    ...(said.associations && said.associations.found.findings.length === 0 ? ['a label that another property gives away'] : []),
    ...(said.duplicates && said.duplicates.found.groups.every((g) => g.intended) ? ['pictures that are there more than once'] : []),
    ...(said.explore && said.explore.found.report.doubtful.length === 0 ? ['labels that differ from everything that looks alike'] : []),
  ]);
  const needs = $derived([
    ...(said.agreement ? [] : [{ says: 'Whether two people label alike: it needs two annotators.', option: 'check-agreement' }]),
    ...(said.leakage?.found.not_looked_at ?? []).map((l) => ({ says: `Leakage: ${l}.`, option: 'leakage' })),
    ...CHECKS.flatMap((p) => (form.lacks[p] ? [{ says: `${{ check: 'Rules', associations: 'Confounding', leakage: 'Leakage', quality: 'Distribution', duplicates: 'Duplicates', explore: 'Similarity' }[p]}: ${form.lacks[p]}`, option: p === 'leakage' ? 'leakage' : `check-${p}` }] : [])),
  ]);
  const classes = $derived(said.quality?.found.classes ?? []);
  const most = $derived(Math.max(1, ...classes.map((c) => c.samples)));

  /** What a card needs to show a picture; those not on a page are asked for. */
  let rows = $state.raw(new Map<string, Row>());
  const SHOWN = 8;
  const wanted = $derived([...new Set(cards.flatMap((c) => c.samples.slice(0, SHOWN)))].sort());
  $effect(() => {
    const samples = wanted;
    void data.overview?.revision;
    if (samples.length === 0) return;
    let here = true;
    void data.ask({ op: 'page', query: { condition: { is: 'listed', samples } }, sort: [], offset: 0, limit: samples.length }).then(
      (page) => {
        if (here) rows = new Map(page.rows.map((r) => [r.id, r]));
      },
      () => {},
    );
    return () => (here = false);
  });
  async function open(sample: string, among: string[]): Promise<void> {
    if (data.label.labels.length === 0) return data.annotateAmong(sample, [{ is: 'listed', samples: among }]);
    await data.leadTo([{ is: 'listed', samples: among }], 'label');
    data.label.at(sample, rows.get(sample) ?? null);
  }
</script>

{#snippet finding(c: Card)}
  <section class="flex flex-col gap-2 rounded-xl bg-card px-4 py-3 ring-1 ring-border" aria-label={c.title} data-testid="finding-{c.id}" data-level={c.level}>
    <h3 class="ov-heading flex items-center gap-2"><span class="size-2 shrink-0 rounded-full {c.level === 'error' ? 'bg-destructive' : c.level === 'warning' ? 'bg-warning' : 'bg-muted-foreground/50'}"></span>{c.title}{#if c.samples.length > 1}<span class="font-normal text-muted-foreground">{c.samples.length} pictures</span>{/if}</h3>
    {#each c.says.slice(0, 3) as says (says)}<p class="ov-text max-w-2xl text-muted-foreground">{says}</p>{/each}
    {#if c.says.length > 3}<button class="self-start text-muted-foreground underline" onclick={() => data.shows(c.part === 'leakage' ? 'leakage' : `check-${c.part}`)}>and {c.says.length - 3} more</button>{/if}
    {#if c.samples.length > 0}
      <div class="flex flex-wrap gap-1.5">
        {#each c.samples.slice(0, SHOWN) as id (id)}
          {@const row = rows.get(id)}
          <button class="flex w-20 flex-col gap-0.5 rounded-lg p-1 text-left hover:bg-accent" title="Look at {row?.name ?? id}" onclick={() => open(id, c.samples)} data-testid="finding-sample">
            <span class="block h-16 w-full overflow-hidden rounded-md bg-field">{#if row}<DataThumb {data} {row} />{/if}</span>
            <span class="truncate text-2xs">{row?.name ?? id}</span>
          </button>
        {/each}
      </div>
    {/if}
    <div class="flex flex-wrap gap-2 empty:hidden">
      {#each c.fixes as f, i (f.title)}<Button size="xs" variant={i === 0 && c.level !== 'info' ? 'default' : 'outline'} disabled={f.changes && (!data.draft || data.busy !== null)} onclick={() => f.does()} data-testid="fix-{c.id}">{f.title}</Button>{/each}
      {#if c.samples.length > SHOWN}<Button size="xs" variant="ghost" onclick={() => data.lead(c.samples)}>Show all {c.samples.length}</Button>{/if}
    </div>
  </section>
{/snippet}

<div class="h-full overflow-y-auto" data-testid="data-check">
  <div class="flex max-w-4xl flex-col gap-2.5 px-5 pt-2 pb-8">
    {#if data.overview!.samples === 0}
      <Empty title="Nothing to check yet">The dataset has no picture. <button class="underline" onclick={() => data.go('setup')}>Set up</button></Empty>
    {:else}
      <div class="flex min-h-7 items-center gap-3">
        <p class="text-sm" role="status" data-testid="check-health">
          {#if !said.check && data.busy}Looking through the dataset…
          {:else if !said.check}<span class="text-muted-foreground">Not looked at yet.</span>
          {:else if grave.length > 0}<b>{grave.length} {grave.length === 1 ? 'thing' : 'things'} to look at</b><span class="text-muted-foreground">, {clear.length} looked for and not found.</span>
          {:else}<b>Nothing to look at.</b> <span class="text-muted-foreground">{clear.length} things were looked for.</span>{/if}
        </p>
        <span class="ml-auto text-muted-foreground" data-testid="check-scope-says">{form.filtered ? `Only the ${data.total} the filter finds` : `All ${form.count} pictures`}</span>
        {#if old.length > 0}<span class="text-warning" data-testid="check-old">{old.length} out of date</span>{/if}
        <Button size="xs" variant="outline" disabled={data.busy !== null || form.count === 0} onclick={() => form.look(true)} data-testid="check-again"><RefreshCw />Look again</Button>
      </div>
      {#each grave as c (c.id)}{@render finding(c)}{/each}
      {#if classes.length > 0}
        <section class="flex flex-col gap-1.5 rounded-xl bg-card px-4 py-3 ring-1 ring-border" aria-label="How many of each" data-testid="check-balance">
          <h3 class="ov-heading">How many of each</h3>
          {#each classes as c (c.class)}
            <button class="grid grid-cols-[8rem_minmax(0,1fr)_5rem] items-center gap-2.5 rounded-md text-left hover:bg-accent" title="Show them" onclick={() => data.leadTo([{ is: 'annotations', filter: { class: c.class } }])}>
              <span class="flex items-center gap-1.5 truncate"><span class="size-2 shrink-0 rounded-full" style:background={data.classes.get(c.class)?.color ?? 'var(--muted-foreground)'}></span>{data.className(c.class)}</span>
              <span class="h-2.5 rounded-sm opacity-70" style:width="{(100 * c.samples) / most}%" style:background={data.classes.get(c.class)?.color ?? 'var(--muted-foreground)'}></span>
              <span class="text-muted-foreground tabular-nums">{c.samples}</span>
            </button>
          {/each}
        </section>
      {/if}
      {#each notes as c (c.id)}{@render finding(c)}{/each}
      {#if needs.length > 0}
        <details class="ov-part" data-testid="check-needs">
          <summary>{needs.length} not looked at, and what each needs</summary>
          <ul class="flex flex-col gap-1 pt-1.5 pl-4">{#each needs as n, i (i)}<li><button class="text-left text-muted-foreground underline-offset-2 hover:text-foreground hover:underline" onclick={() => data.shows(n.option)}>{n.says}</button></li>{/each}</ul>
        </details>
      {/if}
      {#if clear.length > 0}
        <details class="ov-part" data-testid="check-clear">
          <summary><Check class="mr-1 inline size-3.5 text-primary" />{clear.length} looked for and not found</summary>
          <ul class="flex flex-col gap-0.5 pt-1.5 pl-4 text-muted-foreground">{#each clear as c, i (i)}<li>{words(c).replace(/^./, (x) => x.toUpperCase())}</li>{/each}</ul>
        </details>
      {/if}
      <Options {data} {types} groups={['check']} />
    {/if}
  </div>
</div>
